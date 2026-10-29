//! Fixed-step conversion at the Java boundary.
//!
//! The source solver expresses rates per update. This module turns those into
//! elapsed-time rates; the vehicle itself owns the resulting continuous pose.
//! It deliberately contains no shadow position, wheel, or angle state.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::unused_self
)]

/// Immutable runtime choices, separate from per-vehicle integration state.
#[derive(Clone, Copy, bevy_ecs::prelude::Resource)]
pub(crate) struct PhysicsOptions {
    pub experimental_scaling: bool,
    pub scheduled_roughness: bool,
}
impl Default for PhysicsOptions {
    fn default() -> Self {
        Self {
            experimental_scaling: true,
            scheduled_roughness: true,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Step {
    pub scale: f32,
    pub experimental_scaling: bool,
    pub scheduled_roughness: bool,
}

impl Step {
    pub const SOURCE: Self = Self {
        scale: 1.0,
        experimental_scaling: false,
        scheduled_roughness: false,
    };

    /// Only the source comparison path reproduces Java's integer narrowing.
    /// A modern step does not change arithmetic policy when its duration is one.
    pub fn uses_source_arithmetic(self) -> bool {
        !self.experimental_scaling && self.scale.to_bits() == 1.0_f32.to_bits()
    }

    pub fn at(hz: u32) -> Self {
        Self {
            scale: crate::race::LEGACY_UPDATES_PER_SECOND / hz as f32,
            ..Self::SOURCE
        }
    }
    /// Speculative per-update impulses/corrections are isolated from rates.
    pub fn experimental_factor(self) -> f32 {
        if self.experimental_scaling {
            self.scale
        } else {
            1.0
        }
    }
    pub fn with_scheduled_roughness(mut self, enabled: bool) -> Self {
        self.scheduled_roughness = enabled;
        self
    }
    pub fn with_experimental_scaling(mut self, enabled: bool) -> Self {
        self.experimental_scaling = enabled;
        self
    }
}

/// Elapsed-time state which has no natural home in a single source counter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Integration {
    /// Last movement pass's contact, retained for the next AI sensing phase.
    pub(crate) wall_contact: bool,
    pub(crate) ground_contact_time: f32,
    /// Fraction of an authored roughness period. Advances even when no burst
    /// can be applied, so leaving the surface never queues deferred kicks.
    pub(crate) roughness_phase: f64,
    /// Remaining forward traction capacity for a pending drive-speed handoff,
    /// in authored velocity units. Pauses across partial support.
    pub(crate) drive_reconciliation: Option<f32>,
    pub(crate) skid_time: f32,
    pub(crate) stunt_surface_time: f32,
    pub(crate) stunt_landing_time: f32,
    pub(crate) capsized_time: f32,
    pub(crate) power_boost_remainder: f32,
    pub(crate) destruction_time: f32,
}

/// Adapt one fixed step to the source solver's units and random cadence.
pub(crate) struct MotionStep<'a> {
    timing: Step,
    state: &'a mut Integration,
}

impl<'a> MotionStep<'a> {
    pub fn new(timing: Step, state: &'a mut Integration) -> Self {
        Self { timing, state }
    }

    pub fn experimental(&self) -> bool {
        self.timing.experimental_scaling
    }
    /// Whole roughness bursts due this physics tick. This is an explicit
    /// alternative disturbance clock; normal forces still use the actual dt.
    #[allow(
        clippy::cast_sign_loss,
        reason = "Validated positive step and fractional phase give a nonnegative whole-period count"
    )]
    pub fn rough_bursts(&mut self) -> u32 {
        if !self.timing.scheduled_roughness {
            self.state.roughness_phase = 0.0;
            return 1;
        }
        let elapsed = self.state.roughness_phase + f64::from(self.scale());
        let whole = elapsed.floor();
        self.state.roughness_phase = elapsed - whole;
        whole as u32
    }

    /// Keep untransferred drive demand within the remaining source grip budget.
    /// Java transfers one update's grip, then synchronizes driving speed with
    /// the wheels. Fine steps consume that same capacity instead of discarding
    /// it after the first fractional correction. No wheel impulse is added here.
    /// [Source reset](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L854).
    pub fn reconcile_drive_speed(
        &mut self,
        requested: f32,
        physical: f32,
        grip_rate: f32,
        target_reached: bool,
    ) -> (f32, bool) {
        if !self.experimental() {
            self.cancel_drive_reconciliation();
            return (physical, true);
        }
        let elapsed = self.scale();
        let remaining = self.state.drive_reconciliation.get_or_insert(grip_rate);
        *remaining = (*remaining - grip_rate * elapsed).max(0.0);
        if *remaining == 0.0 || target_reached {
            self.cancel_drive_reconciliation();
            (physical, true)
        } else {
            (
                physical + (requested - physical).clamp(-*remaining, *remaining),
                false,
            )
        }
    }
    pub fn cancel_drive_reconciliation(&mut self) {
        self.state.drive_reconciliation = None;
    }

    /// Predict vertical travel from the velocity after the gravity kick.
    /// Experimental motion uses constant acceleration: `v_end*h - g*h²/2`.
    /// The reference path retains Java's original kick-then-drift ordering.
    pub fn vertical_displacement(&self, endpoint_velocity: f32, acceleration: f32) -> f32 {
        let h = self.scale();
        let travel = endpoint_velocity * h;
        if self.experimental() {
            travel - acceleration * h * h * 0.5
        } else {
            travel
        }
    }

    /// Recover the endpoint velocity from a fitted trajectory, rather than
    /// treating its average travel rate as a new instantaneous velocity.
    pub fn vertical_endpoint_velocity(&self, displacement: f32, acceleration: f32) -> f32 {
        let mean = displacement / self.scale();
        if self.experimental() {
            mean + acceleration * self.scale() * 0.5
        } else {
            mean
        }
    }

    /// Extend the slope's authored retention `r = 1 - normal_y / divisor`
    /// over elapsed time. Solve the corresponding normal damping with constant
    /// gravity, rather than dividing the entire geometric overlap by dt.
    /// Position projection and source support tests remain in Mad.drive order.
    /// [Source feedback](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1184).
    /// See docs/ramp-damping-candidate.md for the derivation and limits.
    pub fn slope_feedback(
        &self,
        depth: f32,
        start_depth: f32,
        normal_y: f32,
        divisor: f32,
        acceleration: f32,
    ) -> f32 {
        let fraction = f64::from(normal_y) / f64::from(divisor);
        if !(self.experimental() && fraction > 0.0 && fraction < 1.0) {
            // Overhanging/degenerate source planes have no upward-facing
            // relaxation model; retain their original response, not a clamped r.
            return depth / divisor;
        }
        let h = f64::from(self.scale());
        let c = f64::from(normal_y);
        let gravity = f64::from(acceleration);
        let start = f64::from(start_depth);
        // Infer the free trajectory's initial normal rate. This is the same
        // geometry which the source feedback observes, before applying its kick.
        let initial = (f64::from(depth) - start) / h - gravity * c * h * 0.5;
        let entry = if start < 0.0 {
            let root = libm::sqrt(initial * initial - 2.0 * gravity * c * start);
            // Stable positive root of start + initial*t + g*c*t²/2 = 0.
            if initial >= 0.0 {
                -2.0 * start / (initial + root)
            } else {
                (root - initial) / (gravity * c)
            }
        } else {
            0.0
        };
        let duration = (h - entry).max(0.0);
        let incoming = initial + gravity * c * entry;
        let rate = -libm::log1p(-fraction);
        let fade = -libm::expm1(-rate * duration);
        // Only motion damping follows the clock. Preserve the source's
        // pre-existing geometric correction once; it is not a spring load.
        let correction = fade / c * incoming
            + gravity * (duration - fade / rate)
            + start.max(0.0) / f64::from(divisor);
        // A unilateral ramp may push out but cannot pull a separating point in.
        correction.max(0.0) as f32
    }

    pub fn adjustment(&self, amount: f32) -> f32 {
        amount * self.timing.experimental_factor()
    }
    pub fn noise(&self, amount: f32) -> f32 {
        if self.experimental() {
            amount * libm::sqrtf(self.scale())
        } else {
            amount
        }
    }
    /// Convert an observed heading displacement, not a geometric penetration, to a rate.
    pub fn heading_rate_from_change(&self, amount: f32) -> f32 {
        amount / self.timing.experimental_factor()
    }
    /// Bound an already integrated air-control change. The source tests the
    /// bound before adding/subtracting, allowing a tick-sized overshoot.
    pub fn air_growth(&self, value: f32) -> f32 {
        if self.experimental() {
            value.min(20.0)
        } else {
            value
        }
    }
    pub fn air_release(&self, value: f32, floor: f32) -> f32 {
        if self.experimental() {
            value.max(floor)
        } else {
            value
        }
    }
    pub fn scale(&self) -> f32 {
        self.timing.scale
    }

    pub fn uses_source_arithmetic(&self) -> bool {
        self.timing.uses_source_arithmetic()
    }

    pub fn add_ground_contact_time(&mut self, amount: f32) {
        self.state.ground_contact_time += amount;
    }
    pub fn ground_contact_time(&self) -> f32 {
        self.state.ground_contact_time
    }
    pub fn clear_ground_contact_time(&mut self) {
        self.state.ground_contact_time = 0.0;
    }
    pub fn skid_counter(&mut self, skidding: bool) -> i32 {
        if skidding {
            self.state.skid_time += self.timing.scale;
        } else {
            self.state.skid_time = 0.0;
        }
        self.state.skid_time as i32
    }
    pub fn decay_skid_counter(&mut self) -> i32 {
        self.state.skid_time = (self.state.skid_time - 2.0 * self.timing.scale).max(0.0);
        self.state.skid_time as i32
    }
    pub fn add_destruction_time(&mut self, amount: f32) -> f32 {
        self.state.destruction_time += amount;
        self.state.destruction_time
    }
    pub fn clear_destruction_time(&mut self) {
        self.state.destruction_time = 0.0;
    }
    pub fn steering(&self, current: f32, turn: i32, speed: f32, left: bool, right: bool) -> f32 {
        let mut steering = current;
        if right {
            steering = (steering - turn as f32 * self.timing.scale).max(-36.0);
        }
        if left {
            steering = (steering + turn as f32 * self.timing.scale).min(36.0);
        }
        if !left && !right {
            let rate = if speed.abs() < 10.0 {
                1.0
            } else {
                (turn * 2) as f32
            } * self.timing.scale;
            steering = if steering.abs() <= rate {
                0.0
            } else {
                steering - steering.signum() * rate
            };
        }
        steering
    }
    pub fn angle(&self, value: f32) -> f32 {
        value * self.timing.scale
    }
    /// Retain fractional integrated pose at configured rates so sub-tick motion
    /// is not lost. Reference execution keeps Java's integer pose narrowing.
    pub fn source_integer(&self, value: f32) -> f32 {
        if self.uses_source_arithmetic() {
            value as i32 as f32
        } else {
            value
        }
    }
    /// Derived inverse-trig results retain Java's narrowing at every rate.
    pub fn source_double_integer(&self, value: f64) -> f32 {
        value as i32 as f32
    }
    pub fn record_wall_contact(&mut self, contact: bool) {
        self.state.wall_contact = contact;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timer_and_steering_rates_follow_elapsed_time() {
        for hz in [21, 60, 120, 240] {
            let mut state = Integration::default();
            let timing = Step::at(hz);
            let mut steering = 0.0;
            for _ in 0..hz {
                let mut step = MotionStep::new(timing, &mut state);
                step.add_ground_contact_time(step.scale());
                steering = step.steering(steering, 1, 0.0, true, false);
            }
            let authored = crate::race::LEGACY_UPDATES_PER_SECOND;
            assert!((state.ground_contact_time - authored).abs() < 0.001);
            assert!((steering - authored).abs() < 0.001);
        }
    }
    #[test]
    fn modern_pose_precision_does_not_depend_on_step_duration() {
        let mut state = Integration::default();
        let reference = MotionStep::new(Step::SOURCE, &mut state).source_integer(-0.5);
        assert_eq!(reference, 0.0);
        for h in [0.125, 0.5, 1.0] {
            let timing = Step {
                scale: h,
                ..Step::SOURCE
            }
            .with_experimental_scaling(true);
            assert_eq!(
                MotionStep::new(timing, &mut state).source_integer(-0.5),
                -0.5
            );
        }
    }

    #[test]
    fn derived_angles_keep_java_narrowing_independent_of_rate() {
        let mut state = Integration::default();
        for timing in [Step::SOURCE, Step::at(120)] {
            let step = MotionStep::new(timing, &mut state);
            assert!((step.source_double_integer(1.999_999_999) - 1.0).abs() < f32::EPSILON);
        }
    }
}
