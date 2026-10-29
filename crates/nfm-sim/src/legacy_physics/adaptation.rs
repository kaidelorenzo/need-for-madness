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

    /// Differentiate the authored gravity flow at the end of the interval.
    /// Its stored source rate is v(h), but dy/dh = v(h) + g/2. Contact
    /// restitution must use that motion rate, including when v(h) is negative
    /// while the point is actually arriving downward. Impulse deltas have the
    /// same units in both frames, so apply the delta to the stored rate directly.
    pub fn gravity_motion_rate(self, source_rate: f32, acceleration: f32) -> f32 {
        if self.experimental_scaling {
            source_rate + acceleration * 0.5
        } else {
            source_rate
        }
    }

    /// Express a physical vertical target in the stored source-rate convention.
    /// In particular, stationary support targets -g/2, not zero, when using
    /// the authored gravity flow. This prevents grip from creating downwards
    /// motion that the contact response would turn into a fresh resting bounce.
    pub fn gravity_source_rate(self, motion_rate: f32, acceleration: f32) -> f32 {
        motion_rate - self.gravity_motion_rate(0.0, acceleration)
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

    /// Fractional flow of Java's kick-then-drift gravity update. The native map
    /// is v' = v + g, y' = y + v + g. Its constant-acceleration interpolation
    /// is y(h) = y + v*h + g*h*(h+1)/2. Ordinary semi-implicit substeps omit
    /// g*h*(1-h)/2, resolving extra small hops that the source map suppresses.
    /// This shifts positions only; stored wheel rates retain their source units.
    /// [Source gravity kick](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L648).
    pub fn gravity_position_offset(&self, acceleration: f32) -> f32 {
        if self.experimental() {
            let h = self.scale();
            acceleration * 0.5 * h * (1.0 - h)
        } else {
            0.0
        }
    }

    pub fn gravity_motion_rate(&self, source_rate: f32, acceleration: f32) -> f32 {
        self.timing.gravity_motion_rate(source_rate, acceleration)
    }
    pub fn gravity_source_rate(&self, motion_rate: f32, acceleration: f32) -> f32 {
        self.timing.gravity_source_rate(motion_rate, acceleration)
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

    pub fn is_source_step(&self) -> bool {
        self.timing.scale.to_bits() == 1.0_f32.to_bits()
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
        if self.is_source_step() {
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
    fn derived_angles_keep_java_narrowing_independent_of_rate() {
        let mut state = Integration::default();
        for timing in [Step::SOURCE, Step::at(120)] {
            let step = MotionStep::new(timing, &mut state);
            assert!((step.source_double_integer(1.999_999_999) - 1.0).abs() < f32::EPSILON);
        }
    }
}
