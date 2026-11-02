//! Receding-horizon driving through the actual car solver, not a bicycle model.
use super::{Context, config::Lookahead, input, planning::Plan, ticks};
use crate::{forecast::MotionForecast, input::Input};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ControlPlan {
    first: Input,
    later: Input,
    switch_after: u32,
    elapsed: u32,
    brake_first: bool,
}
impl ControlPlan {
    fn new(first: Input, later: Input, switch_after: u32) -> Self {
        Self {
            first,
            later,
            switch_after,
            elapsed: 0,
            brake_first: false,
        }
    }
    pub fn take(&mut self, speed: f32, limit: f32) -> Input {
        let control = if self.elapsed < self.switch_after {
            self.first
        } else {
            self.later
        };
        let stopping = self.brake_first && self.elapsed < self.switch_after;
        let limit = if stopping { 0.0 } else { limit };
        self.elapsed = self.elapsed.saturating_add(1);
        // Steering is planned; throttle remains feedback-controlled each tick.
        // Down is also reverse, so a held braking sample must stop at its limit.
        let bits = control.bits() & !(Input::UP | Input::DOWN);
        if stopping && speed.abs() <= 3.0 {
            return input(bits | Input::HANDBRAKE);
        }
        input(
            bits | if speed > limit + 3.0 {
                Input::DOWN
            } else {
                Input::UP
            },
        )
    }
    pub fn digest(self, d: &mut crate::digest::Digest) {
        d.byte(self.first.bits());
        d.byte(self.later.bits());
        d.u32(self.switch_after);
        d.u32(self.elapsed);
        d.flag(self.brake_first);
    }
}
#[derive(Clone, Copy)]
struct Score {
    unsafe_contact: bool,
    damage: i32,
    distance: f64,
}
impl Score {
    fn better(self, other: Self) -> bool {
        (self.unsafe_contact, self.damage)
            .cmp(&(other.unsafe_contact, other.damage))
            .then_with(|| self.distance.total_cmp(&other.distance))
            .is_lt()
    }
}

pub(super) fn control(
    ctx: &Context<'_>,
    config: &Lookahead,
    path: &Plan,
    baseline: Input,
) -> Option<ControlPlan> {
    let initial = ctx.forecast()?;
    let first = ticks(config.replan_ms, ctx.hz);
    let horizon = ticks(config.horizon_ms, ctx.hz);
    let corridor = Corridor {
        origin: path.origin,
        corner: path.target.map(|v| v as f32),
        end: path.next.unwrap_or(path.target).map(|v| v as f32),
    };
    let throttle = baseline.bits() & !(Input::LEFT | Input::RIGHT);
    let baseline_steer = baseline.bits() & (Input::LEFT | Input::RIGHT);
    let steering = [baseline_steer, 0, Input::LEFT, Input::RIGHT];
    let mut candidates = Vec::with_capacity(14);
    for (index, &steer) in steering.iter().enumerate() {
        if steering[..index].contains(&steer) {
            continue;
        }
        for later in [0, Input::LEFT, Input::RIGHT] {
            candidates.push(ControlPlan::new(
                input(throttle | steer),
                input(throttle | later),
                first,
            ));
        }
    }
    // Search frequency is not actuator resolution. A pulse can release before
    // the next search, preserving fine steering even with an amortized budget.
    for duration in [1, (first / 2).max(1)] {
        for steer in [Input::LEFT, Input::RIGHT] {
            candidates.push(ControlPlan::new(
                input(throttle | steer),
                input(throttle),
                duration,
            ));
        }
    }
    // Let real braking compete with full-throttle paths, without a turn-speed rule.
    let brake = input(Input::DOWN | baseline_steer);
    let mut braking = ControlPlan::new(brake, brake, horizon);
    braking.brake_first = true;
    candidates.push(braking);
    let mut best = None;
    for candidate in candidates {
        let score = evaluate(&initial, candidate, horizon, corridor, path.speed);
        if best.is_none_or(|(_, previous)| score.better(previous)) {
            best = Some((candidate, score));
        }
    }
    best.map(|(plan, _)| plan)
}
fn evaluate(
    initial: &MotionForecast<'_>,
    mut plan: ControlPlan,
    horizon: u32,
    path: Corridor,
    speed_limit: f32,
) -> Score {
    let mut forecast = initial.clone();
    let mut blocked = false;
    let mut deviation = 0.0_f64;
    for _ in 0..horizon {
        forecast.step(plan.take(forecast.dynamics().speed, speed_limit));
        blocked |= forecast.wall_contact() || forecast.dynamics().is_destroyed();
        deviation = deviation.max(path.distance(forecast.position()).1);
    }
    let (remaining, lateral) = path.distance(forecast.position());
    Score {
        unsafe_contact: blocked || forecast.dynamics().capsized,
        damage: forecast
            .dynamics()
            .hitmag
            .saturating_sub(initial.dynamics().hitmag)
            .max(0),
        distance: remaining + lateral + deviation,
    }
}
#[derive(Clone, Copy)]
struct Corridor {
    origin: [f32; 2],
    corner: [f32; 2],
    end: [f32; 2],
}
impl Corridor {
    /// Remaining polyline distance and cross-track error at the closest segment.
    fn distance(self, position: [f32; 3]) -> (f64, f64) {
        let project = |start: [f32; 2], end: [f32; 2]| {
            let delta = [f64::from(end[0] - start[0]), f64::from(end[1] - start[1])];
            let offset = [
                f64::from(position[0] - start[0]),
                f64::from(position[2] - start[1]),
            ];
            let length2 = delta[0] * delta[0] + delta[1] * delta[1];
            let fraction = if length2 > 0.0 {
                ((offset[0] * delta[0] + offset[1] * delta[1]) / length2).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let lateral = libm::hypot(
                offset[0] - fraction * delta[0],
                offset[1] - fraction * delta[1],
            );
            (libm::sqrt(length2) * (1.0 - fraction), lateral)
        };
        let first = project(self.origin, self.corner);
        let second = project(self.corner, self.end);
        if first.1 < second.1 {
            (
                first.0
                    + libm::hypot(
                        f64::from(self.end[0] - self.corner[0]),
                        f64::from(self.end[1] - self.corner[1]),
                    ),
                first.1,
            )
        } else {
            second
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ai::{
            config::{Lookahead, Profile},
            perception::TrackIndex,
        },
        car::CarDefinition,
        definition::RaceDefinition,
        forecast::MotionSource,
        race::{Simulation, Track},
    };

    fn definition(hz: u32) -> RaceDefinition {
        let track = Track {
            trackers: vec![],
            laps: 15,
            ..Track::default()
        };
        RaceDefinition::new(track, vec![CarDefinition::tornado(); 2], 0)
            .unwrap()
            .with_bots(1)
            .unwrap()
            .with_ai_profiles(&[Profile {
                goals: vec![],
                controllers: vec![],
            }])
            .unwrap()
            .with_tick_hz(hz)
            .unwrap()
    }

    #[test]
    fn foresight_starts_turning_early_and_reduces_actual_corner_overshoot() {
        for hz in [21, 120] {
            let definition = definition(hz);
            let mut outcomes = Vec::new();
            for predictive in [false, true] {
                let mut sim = Simulation::from_definition(&definition);
                sim.step([Input::NEUTRAL]);
                let template = sim.ai_observations()[0].clone();
                let mut initial = sim.snapshot();
                initial.cars[1].body.x = 100_000.0;
                initial.cars[0].body.x = 0.0;
                initial.cars[0].body.z = 3500.0;
                initial.cars[0].physics.speed = 200.0;
                initial.cars[0].physics.scz.fill(200.0);
                sim.restore(&initial);
                let index = TrackIndex::new(definition.track());
                let settings = Lookahead::default();
                let period = ticks(settings.replan_ms, hz);
                let mut cached = None;
                let mut maximum = 0.0_f64;
                let mut started_turn = false;
                for tick in 0..hz * 2 {
                    let state = sim.snapshot();
                    let car = &state.cars[0];
                    let source = MotionSource {
                        body: &car.body,
                        dynamics: &car.physics,
                        integration: &car.integration,
                        random: &state.random,
                        timing: sim.motion_timing(),
                    };
                    let forecast = source.capture(definition.track(), definition.cars()[0].spec());
                    let me = template.with_motion(&forecast);
                    let ctx = Context {
                        prediction: Some(source),
                        me: &me,
                        cars: std::slice::from_ref(&me),
                        track: definition.track(),
                        index: &index,
                        progress: &car.progress,
                        race: &state.race,
                        hz,
                    };
                    let passed = car.body.z >= 5000.0;
                    let path = Plan {
                        origin: if passed { [0.0, -5000.0] } else { [0.0, 0.0] },
                        target: if passed { [5000, -5000] } else { [0, -5000] },
                        next: (!passed).then_some([5000, -5000]),
                        arrival: [0, -5000],
                        speed: 500.0,
                        handbrake: false,
                    };
                    let baseline =
                        input(Input::UP | super::super::motion::steer(&me, path.target, 3));
                    let chosen = if predictive {
                        if tick % period == 0 {
                            cached = control(&ctx, &settings, &path, baseline);
                        }
                        cached
                            .as_mut()
                            .map_or(baseline, |plan| plan.take(me.speed, path.speed))
                    } else {
                        baseline
                    };
                    started_turn |= !passed && chosen.pressed(Input::RIGHT);
                    sim.step([chosen]);
                    let actual = sim.snapshot();
                    let p = actual.cars[0].world_pose().position;
                    maximum = maximum.max(
                        Corridor {
                            origin: [0.0, 0.0],
                            corner: [0.0, -5000.0],
                            end: [10000.0, -5000.0],
                        }
                        .distance(p)
                        .1,
                    );
                }
                println!(
                    "CORNER hz={hz} predictive={predictive} maximum_error={maximum:.1} early_turn={started_turn}"
                );
                outcomes.push((maximum, started_turn));
            }
            assert!(
                outcomes[1].1,
                "driver should begin steering before the corner"
            );
            assert!(
                outcomes[1].0 < outcomes[0].0,
                "{hz} Hz reactive/predictive corner error: {outcomes:?}"
            );
        }
    }
    #[test]
    fn a_zero_clearance_limit_is_not_an_explicit_stop_and_pulses_release_on_time() {
        let forward = input(Input::UP | Input::LEFT);
        let later = input(Input::UP);
        let mut pulse = ControlPlan::new(forward, later, 1);
        assert!(pulse.take(0.0, 0.0).pressed(Input::UP));
        assert!(!pulse.take(0.0, 0.0).pressed(Input::LEFT));
        let mut braking = ControlPlan::new(forward, later, 10);
        braking.brake_first = true;
        assert!(braking.take(0.0, 0.0).pressed(Input::HANDBRAKE));
        assert!(!braking.take(-1.0, 0.0).pressed(Input::DOWN));
    }
}
