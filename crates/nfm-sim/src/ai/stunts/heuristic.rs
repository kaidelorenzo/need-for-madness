//! Goal-sized stunt decisions from motion estimates, followed by live feedback.
//! No coupled-physics forecasts, hypothetical race ticks or candidate grids.
use super::{
    Context, FlightState, Input, LEGACY_UPDATES_PER_SECOND, Maneuver, StuntMemory, Stunts, axis,
    input, pitch_control, pitch_projection, upright_errors,
};
use crate::ai::config::ManeuverSelection;

#[derive(Clone, Copy)]
pub(super) enum Choice {
    Maneuver {
        maneuver: Maneuver,
        milliseconds: u16,
        lift: bool,
    },
    Lift,
}
#[expect(
    clippy::struct_excessive_bools,
    reason = "Independent resource, navigation and lift checks"
)]
struct Candidate {
    maneuver: Maneuver,
    milliseconds: u16,
    preparation: f64,
    reward: f32,
    target: bool,
    long_protection: bool,
    navigation: bool,
    /// Advisory tie-break only: resource sufficiency and effort come first.
    landing_error: f32,
    lift: bool,
    estimated_seconds: f64,
}
impl Candidate {
    fn better(&self, other: &Self) -> bool {
        self.target
            .cmp(&other.target)
            .then_with(|| self.long_protection.cmp(&other.long_protection))
            .then_with(|| self.navigation.cmp(&other.navigation))
            .then_with(|| {
                if self.target && other.target {
                    other.total_time().total_cmp(&self.total_time())
                } else {
                    self.reward.total_cmp(&other.reward)
                }
            })
            .then_with(|| other.total_time().total_cmp(&self.total_time()))
            .then_with(|| other.landing_error.total_cmp(&self.landing_error))
            .is_gt()
    }
    fn total_time(&self) -> f64 {
        self.preparation + self.estimated_seconds
    }
}

pub(super) fn needs_reward(ctx: &Context<'_>, config: &Stunts) -> bool {
    !resource_goal(ctx, config, ctx.me.stunt.pending_power())
}
fn resource_goal(ctx: &Context<'_>, config: &Stunts, reward: f32) -> bool {
    let power = ctx.me.power + reward;
    let reserve = if power > 98.0 {
        (if reward > 150.0 { 200.0 } else { 100.0 }) / LEGACY_UPDATES_PER_SECOND
    } else {
        ctx.me.power_reserve_seconds
    };
    power.min(98.0) >= f32::from(config.power_below)
        && reserve * 1000.0 >= f32::from(config.reserve_below_ms)
}

pub(super) fn choose(
    memory: &StuntMemory,
    ctx: &Context<'_>,
    config: &Stunts,
    navigation: Option<Maneuver>,
    landing_error: Option<f32>,
    airtime_ms: f64,
) -> Option<Choice> {
    // A partial scoring threshold is not a complete landing budget. Use it
    // only when no complete maneuver fits, rather than outbidding a safe return.
    [true, false]
        .into_iter()
        .find_map(|finished| {
            best_candidate(
                memory,
                ctx,
                config,
                navigation,
                landing_error,
                airtime_ms,
                finished,
            )
        })
        .map(|best| {
            if best.preparation > 0.0 {
                Choice::Lift
            } else {
                Choice::Maneuver {
                    maneuver: best.maneuver,
                    milliseconds: best.milliseconds,
                    lift: best.lift,
                }
            }
        })
}

fn best_candidate(
    memory: &StuntMemory,
    ctx: &Context<'_>,
    config: &Stunts,
    navigation: Option<Maneuver>,
    landing_error: Option<f32>,
    airtime_ms: f64,
    finished: bool,
) -> Option<Candidate> {
    let start = if config.selection == ManeuverSelection::Cycle {
        memory.next
    } else {
        0
    };
    let mut best: Option<Candidate> = None;
    for maneuver in crate::ai::distinct(
        navigation.into_iter().chain(
            (0..config.maneuvers.len())
                .map(|offset| config.maneuvers[(start + offset) % config.maneuvers.len()]),
        ),
    ) {
        if maneuver.earned(ctx.me.stunt.tabletops)
            || (!maneuver.tabletop()
                && memory.tabletop_axes & if maneuver.roll() { 1 } else { 2 } != 0
                && navigation != Some(maneuver))
        {
            continue;
        }
        let correction = upright_errors(ctx.me.attitude)[usize::from(!maneuver.roll())];
        let (_, _, sign) = axis(ctx, maneuver);
        let estimate = if finished {
            crate::ai::motion::maneuver(
                ctx.me,
                ctx.hz,
                maneuver,
                (sign as f32 * 360.0 + correction).abs(),
                config.max_maneuver_ms,
            )
        } else {
            crate::ai::motion::stunt_opportunity(ctx.me, ctx.hz, maneuver, config.max_maneuver_ms)
        };
        let Some(estimate) = estimate else {
            continue;
        };
        let Some((preparation, roll_lift)) =
            flight_window(memory, ctx, config, maneuver, &estimate, airtime_ms)
        else {
            continue;
        };
        let reward = expected_reward(ctx, maneuver, finished, estimate.degrees);
        // An incomplete maneuver carries extra recovery risk. Do not take that
        // risk unless it supplies a missing resource award. Navigation asks for
        // a complete roll; a partial scoring estimate cannot qualify that move.
        if !finished && (!needs_reward(ctx, config) || !resource_goal(ctx, config, reward)) {
            continue;
        }
        // Opposite loops can erase an earned rotation. Never trade that reward
        // away merely to correct an advisory landing line.
        if reward <= ctx.me.stunt.pending_power() {
            continue;
        }
        if !config.predict_maneuvers
            && maneuver.roll()
            && super::stable_flight(ctx, 15.0, 0.5)
            && !super::obstacles::lateral_maneuver_is_clear(
                ctx,
                sign,
                estimate.input_seconds,
                preparation,
                roll_lift,
            )
        {
            continue;
        }
        let candidate = Candidate {
            maneuver,
            milliseconds: if finished {
                u16::try_from((estimate.seconds * 1000.0).ceil() as i32).ok()?
            } else {
                config.max_maneuver_ms
            },
            preparation,
            reward,
            target: resource_goal(ctx, config, reward),
            // The source grants twice the protection when a cap-reaching
            // stunt earns more than 150. Prefer it when replenishing power.
            long_protection: config.reserve_below_ms > 0
                && needs_reward(ctx, config)
                && reward > 150.0
                && ctx.me.power + reward > 98.0,
            navigation: navigation == Some(maneuver),
            landing_error: landing_error.map_or(0.0, |error| {
                // Signed input duration comes from the existing actuator
                // estimate. Source lateral translation is direct displacement,
                // so comparing mirrored rolls needs no additional rollout.
                let shift = if maneuver.roll() {
                    -maneuver.direction() as f32
                        * ctx.me.handling.airc as f32
                        * LEGACY_UPDATES_PER_SECOND
                        * estimate.input_seconds as f32
                } else {
                    0.0
                };
                (error + shift).abs()
            }),
            lift: roll_lift,
            estimated_seconds: estimate.seconds,
        };
        if config.selection != ManeuverSelection::Reward {
            return Some(candidate);
        }
        if best.as_ref().is_none_or(|old| candidate.better(old)) {
            best = Some(candidate);
        }
    }
    best
}

/// Remaining ballistic window, with optional source Down translation. This
/// checks opportunity, not coupled contact/attitude safety as the oracle does.
fn flight_window(
    memory: &StuntMemory,
    ctx: &Context<'_>,
    config: &Stunts,
    maneuver: Maneuver,
    estimate: &crate::ai::motion::ManeuverEstimate,
    airtime_ms: f64,
) -> Option<(f64, bool)> {
    let (_, _, sign) = axis(ctx, maneuver);
    let seconds = estimate.seconds;
    let margin = f64::from(config.landing_margin_ms) / 1000.0;
    // Down's direct vertical translation is independent of pitch. Credit it
    // for a Down-led maneuver, not a late braking pulse.
    let down = if !maneuver.roll() && sign as f32 * pitch_projection(ctx.me.attitude[0]) > 0.0 {
        seconds
            .midpoint(estimate.input_seconds * f64::from(sign))
            .clamp(0.0, seconds)
    } else {
        0.0
    };
    let vertical = f64::from(ctx.me.velocity[1]);
    let updates = f64::from(LEGACY_UPDATES_PER_SECOND);
    // Recover local support clearance from the existing landing estimate.
    let base = airtime_ms / 1000.0 * updates;
    let height = (3.5 * base * base - vertical * base).max(0.0);
    let needed = (seconds + margin) * updates;
    let lift = f64::from(ctx.me.handling.airc);
    let clearance = height + vertical * needed - 3.5 * needed * needed + lift * down * updates;
    let roll_lift = !config.predict_maneuvers && maneuver.roll() && clearance < 0.0;
    let clearance = if roll_lift {
        clearance + lift * needed
    } else {
        clearance
    };
    if clearance >= 0.0 {
        return Some((0.0, roll_lift));
    }
    if config.predict_maneuvers {
        return None;
    }
    let budget = match memory.flight {
        FlightState::Lifting { remaining } => f64::from(remaining) / f64::from(ctx.hz),
        _ => f64::from(config.max_maneuver_ms) / 1000.0,
    };
    let hold = lift_time(clearance, vertical - 7.0 * needed + lift)? / updates;
    (hold <= budget).then_some((hold, roll_lift))
}

fn expected_reward(ctx: &Context<'_>, maneuver: Maneuver, finished: bool, degrees: f32) -> f32 {
    let (_, _, sign) = axis(ctx, maneuver);
    let axis = usize::from(!maneuver.roll());
    let correction = upright_errors(ctx.me.attitude)[axis];
    let mut progress = ctx.me.stunt;
    // Yaw is incidental to these roll/pitch maneuvers. It may unwind before
    // landing, so it must not be required for the predicted refill to succeed.
    progress.rotation[2] = 0.0;
    if finished && maneuver.tabletop() {
        progress.rotation[axis] -= correction;
        progress.tabletops[if maneuver.roll() {
            0
        } else if sign < 0 {
            1
        } else {
            2
        }] = true;
    } else {
        progress.rotation[axis] -= if finished {
            correction + sign as f32 * 360.0
        } else {
            degrees
        };
    }
    if finished && !maneuver.tabletop() {
        // Account for the controller's completion band before claiming a full
        // power refresh. The source awards protection only on strict overflow.
        let target = progress.rotation[axis];
        progress.rotation[axis] = target - crate::ai::motion::MANEUVER_ANGLE_TOLERANCE;
        let low = progress.power();
        progress.rotation[axis] = target + crate::ai::motion::MANEUVER_ANGLE_TOLERANCE;
        return low.min(progress.power());
    }
    progress.power()
}

/// Compose translation with roll/landing feedback without cancelling pitch correction.
pub(super) fn lift_control(ctx: &Context<'_>, control: Input) -> Input {
    if control.bits() & (Input::UP | Input::DOWN) != 0 {
        return control;
    }
    let error = upright_errors(ctx.me.attitude)[1]
        - crate::ai::motion::stopping_rotation(
            ctx.me.angular_rate()[1],
            ctx.me.handling.airs * 0.5,
        );
    let pitch = pitch_control(error, ctx.me.attitude[0], 5.0);
    input(
        control.bits()
            | if pitch == 0 {
                Input::UP | Input::DOWN
            } else {
                pitch
            },
    )
}

/// Earliest hold that opens the required window: c + b*t - 3.5*t² >= 0.
/// Returning None means holding lift cannot make this window feasible.
fn lift_time(clearance: f64, slope: f64) -> Option<f64> {
    let discriminant = slope * slope + 14.0 * clearance;
    if slope <= 0.0 || discriminant < 0.0 {
        return None;
    }
    Some((-2.0 * clearance) / (slope + libm::sqrt(discriminant)))
}

#[cfg(test)]
mod tests {
    use super::{Candidate, Maneuver, expected_reward, lift_time};

    #[test]
    fn prefers_longer_power_protection_when_both_stunts_meet_the_target() {
        let short = Candidate {
            maneuver: Maneuver::RollLeft,
            milliseconds: 500,
            preparation: 0.0,
            reward: 90.0,
            target: true,
            long_protection: false,
            navigation: true,
            landing_error: 0.0,
            lift: false,
            estimated_seconds: 0.5,
        };
        let long = Candidate {
            maneuver: Maneuver::BackFlip,
            milliseconds: 800,
            reward: 155.0,
            long_protection: true,
            navigation: false,
            estimated_seconds: 0.8,
            ..short
        };
        assert!(long.better(&short));
        assert!(!short.better(&long));
    }

    #[test]
    fn equally_useful_rolls_choose_the_direction_that_reduces_lateral_error() {
        use crate::ai::{
            Context,
            config::{Maneuver, ManeuverSelection, Stunts},
            perception::TrackIndex,
        };
        let mut sim = crate::race::Simulation::default();
        sim.step([crate::input::Input::NEUTRAL; 2]);
        let snapshot = sim.snapshot();
        let mut car = sim.ai_observations()[0].clone();
        car.attitude = [0.0; 2];
        car.air_control = [0.0; 4];
        car.power = 40.0;
        car.power_reserve_seconds = 0.0;
        car.stunt = crate::legacy_physics::StuntProgress::default();
        let track = crate::race::Track::default();
        let index = TrackIndex::new(&track);
        let ctx = Context {
            planning_lead: 0,
            prediction: None,
            progress: &snapshot.cars[0].progress,
            track: &track,
            cars: &[],
            me: &car,
            hz: 120,
            index: &index,
            race: &snapshot.race,
        };
        let config = Stunts {
            maneuvers: vec![Maneuver::RollLeft, Maneuver::RollRight],
            selection: ManeuverSelection::Reward,
            max_maneuver_ms: 4000,
            ..Default::default()
        };
        let memory = crate::ai::stunts::StuntMemory::default();
        let choose = |error| {
            super::best_candidate(&memory, &ctx, &config, None, Some(error), 6000.0, true).unwrap()
        };
        let left = choose(-500.0);
        let right = choose(500.0);
        assert_ne!(left.maneuver, right.maneuver);
        assert_eq!(left.reward, right.reward);
        assert_eq!(left.milliseconds, right.milliseconds);
        assert!(left.landing_error < 500.0 && right.landing_error < 500.0);
    }

    #[test]
    fn a_completed_roll_does_not_promise_ideal_rotation_or_incidental_yaw() {
        let mut sim = crate::race::Simulation::default();
        sim.step([crate::input::Input::NEUTRAL; 2]);
        let snapshot = sim.snapshot();
        let mut car = sim.ai_observations()[0].clone();
        car.attitude = [0.0; 2];
        car.stunt = crate::legacy_physics::StuntProgress::default();
        let track = crate::race::Track::default();
        let index = crate::ai::perception::TrackIndex::new(&track);
        for yaw in [0.0, 180.0, -360.0] {
            car.stunt.rotation[2] = yaw;
            let ctx = crate::ai::Context {
                planning_lead: 0,
                prediction: None,
                progress: &snapshot.cars[0].progress,
                track: &track,
                cars: &[],
                me: &car,
                hz: 120,
                index: &index,
                race: &snapshot.race,
            };
            for maneuver in [
                crate::ai::config::Maneuver::RollLeft,
                crate::ai::config::Maneuver::RollRight,
            ] {
                let reward = expected_reward(&ctx, maneuver, true, 360.0);
                assert_eq!(reward, 345.0 / 24.0);
                assert!(
                    83.4 + reward < 98.0,
                    "this landing does not refresh protection"
                );
            }
        }
    }

    #[test]
    fn a_partial_scoring_opportunity_cannot_qualify_an_unneeded_navigation_loop() {
        let mut sim = crate::race::Simulation::default();
        sim.step([crate::input::Input::NEUTRAL; 2]);
        let snapshot = sim.snapshot();
        let mut car = sim.ai_observations()[0].clone();
        car.attitude = [0.0; 2];
        car.air_control = [0.0; 4];
        car.stunt = crate::legacy_physics::StuntProgress::default();
        car.power = 98.0;
        car.power_reserve_seconds = 10.0;
        let track = crate::race::Track::default();
        let index = crate::ai::perception::TrackIndex::new(&track);
        let ctx = crate::ai::Context {
            planning_lead: 0,
            prediction: None,
            progress: &snapshot.cars[0].progress,
            track: &track,
            cars: &[],
            me: &car,
            hz: 21,
            index: &index,
            race: &snapshot.race,
        };
        let config = crate::ai::config::Stunts {
            power_below: 98,
            reserve_below_ms: 2000,
            ..Default::default()
        };
        let memory = crate::ai::stunts::StuntMemory::default();
        assert!(!super::needs_reward(&ctx, &config));
        assert!(
            super::best_candidate(
                &memory,
                &ctx,
                &config,
                Some(crate::ai::config::Maneuver::RollLeft),
                None,
                2000.0,
                false
            )
            .is_none()
        );
        assert!(
            super::best_candidate(
                &memory,
                &ctx,
                &config,
                Some(crate::ai::config::Maneuver::RollLeft),
                None,
                4000.0,
                true
            )
            .is_some(),
            "a complete qualified navigation loop remains available"
        );
        let mut low = car.clone();
        low.power = 97.0;
        low.power_reserve_seconds = 0.0;
        let deficit = crate::ai::Context { me: &low, ..ctx };
        assert!(super::needs_reward(&deficit, &config));
        assert!(
            super::best_candidate(
                &memory,
                &deficit,
                &config,
                Some(crate::ai::config::Maneuver::RollLeft),
                None,
                2000.0,
                false
            )
            .is_some(),
            "a useful partial reward remains available for a real deficit"
        );
    }

    #[test]
    fn lift_hold_opens_a_real_window_and_does_not_wait_when_gravity_wins() {
        let hold = lift_time(-100.0, 70.0).unwrap();
        assert!((-100.0 + 70.0 * hold - 3.5 * hold * hold).abs() < 1e-9);
        assert!(lift_time(-100.0, -1.0).is_none());
        assert!(lift_time(-1000.0, 1.0).is_none());
    }
}
