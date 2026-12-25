//! Fixed-step conversion at the Java boundary.
//!
//! The source solver expresses rates per update. This module turns those into
//! elapsed-time rates; the vehicle itself owns the resulting continuous pose.
//! Contact probes are temporary geometry; persistent state holds elapsed clocks
//! and sample validity. Optional collision history retains centered probe travel.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::unused_self
)]

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum CarImpact {
    #[default]
    Original,
    ApproachGuard,
    ImpactWear,
    #[cfg(test)]
    Study(super::collision_trace::Envelope),
    #[cfg(test)]
    Fractional(super::fractional::Method),
    #[cfg(test)]
    Encounter(super::fractional::Method),
    #[cfg(test)]
    Decay(super::decay::Curve, super::decay::Scope),
    #[cfg(test)]
    ReadEntry {
        gate: bool,
        impulse: bool,
    },
    #[cfg(test)]
    PairWindow {
        first: u8,
        last: u8,
    },
    #[cfg(test)]
    Centered(u8),
    #[cfg(test)]
    Follow(super::follow_up::Rule),
    #[cfg(test)]
    Deform(super::follow_up::Rule),
    #[cfg(test)]
    Share(super::collision_trace::Reach),
    #[cfg(test)]
    Ramp {
        percent: u8,
        follow_only: bool,
    },
    #[cfg(test)]
    Progress(super::collision_trace::Progression),
    Single,
    Outward,
    Relative,
    Repeated {
        clear_dominance: bool,
        cap_radius: bool,
        guard_opening: bool,
    },
    /// Assigned only for a pair whose first impact was already processed.
    Sustained,
}

impl CarImpact {
    pub const BUILD: Self = if cfg!(feature = "single-impact") {
        Self::Single
    } else if cfg!(feature = "approach-guard") {
        Self::ApproachGuard
    } else if cfg!(feature = "outward-impacts") {
        Self::Outward
    } else if cfg!(feature = "relative-impacts") {
        Self::Relative
    } else if cfg!(any(
        feature = "clear-dominance",
        feature = "cap-contact-radius",
        feature = "opening-guard"
    )) {
        Self::Repeated {
            clear_dominance: cfg!(feature = "clear-dominance"),
            cap_radius: cfg!(feature = "cap-contact-radius"),
            guard_opening: cfg!(feature = "opening-guard"),
        }
    } else {
        Self::ImpactWear
    };
}

/// The lower slot owns the pair. A bit represents actual wheel overlap,
/// independent of the broader region where Java remembers dominance.
/// The encounter experiment reuses this bit for a shove within that region.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct CarContacts(pub(crate) [u64; crate::roster::MAX_PLAYERS.div_ceil(64)]);

impl CarContacts {
    pub fn contains(self, slot: usize) -> bool {
        self.0[slot / 64] & (1 << (slot % 64)) != 0
    }

    pub fn insert(&mut self, slot: usize) {
        self.0[slot / 64] |= 1 << (slot % 64);
    }
}

/// Immutable runtime choices, separate from per-vehicle integration state.
/// Experimental adaptations include discrete operators whose finite-step
/// behavior breaks under subdivision. Native source-defect repairs remain
/// separate under `java_bug_fixes`.
#[derive(Clone, Copy, bevy_ecs::prelude::Resource)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Independent synchronized physics options, not mutually exclusive states"
)]
pub(crate) struct PhysicsOptions {
    pub experimental_scaling: bool,
    pub contact_history: bool,
    pub scheduled_roughness: bool,
    pub java_bug_fixes: bool,
}
impl Default for PhysicsOptions {
    fn default() -> Self {
        Self {
            experimental_scaling: true,
            contact_history: true,
            scheduled_roughness: true,
            java_bug_fixes: true,
        }
    }
}

#[derive(Clone, Copy)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Independent synchronized physics options, not mutually exclusive states"
)]
pub(crate) struct Step {
    /// Elapsed authored updates, not an impulse-strength multiplier.
    pub authored_dt: f32,
    pub car_impact: CarImpact,
    pub experimental_scaling: bool,
    pub contact_history: bool,
    pub scheduled_roughness: bool,
    pub java_bug_fixes: bool,
}

impl Step {
    pub const SOURCE: Self = Self {
        authored_dt: 1.0,
        car_impact: CarImpact::Original,
        experimental_scaling: false,
        contact_history: false,
        scheduled_roughness: false,
        java_bug_fixes: false,
    };

    /// Only the source comparison path reproduces Java's integer narrowing.
    /// A modern step does not change arithmetic policy when its duration is one.
    pub fn uses_source_arithmetic(self) -> bool {
        !self.experimental_scaling && self.authored_dt.to_bits() == 1.0_f32.to_bits()
    }

    pub fn at(hz: u32) -> Self {
        Self {
            authored_dt: crate::race::LEGACY_UPDATES_PER_SECOND / hz as f32,
            car_impact: CarImpact::BUILD,
            ..Self::SOURCE
        }
    }
    pub fn with_contact_history(mut self, enabled: bool) -> Self {
        self.contact_history = enabled;
        self
    }
    pub fn with_scheduled_roughness(mut self, enabled: bool) -> Self {
        self.scheduled_roughness = enabled;
        self
    }
    pub fn with_java_bug_fixes(mut self, enabled: bool) -> Self {
        self.java_bug_fixes = enabled;
        self
    }
    pub fn with_experimental_scaling(mut self, enabled: bool) -> Self {
        self.experimental_scaling = enabled;
        self
    }
}

/// Saved clocks and sample validity, separate from source dynamics.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Integration {
    #[cfg(test)]
    pub(crate) loads: std::collections::BTreeMap<usize, super::decay::Load>,
    #[cfg(test)]
    pub(crate) outgoing: std::collections::BTreeMap<usize, super::follow_up::Outgoing>,
    #[cfg(test)]
    pub(crate) prior_pair: Option<Box<super::collision_trace::Probes>>,
    #[cfg(test)]
    pub(crate) anchors: Option<Box<[Option<super::collision_trace::Anchor>; 16]>>,
    pub(crate) car_contacts: CarContacts,
    /// Cumulative horizontal velocity exchange per opponent while caught.
    pub(crate) impact_load: std::collections::BTreeMap<usize, f32>,
    /// Opponent slot to the relative speed squared at first probe overlap.
    pub(crate) contact_speeds: std::collections::BTreeMap<usize, i32>,
    pub(crate) contact_history: Option<super::contact_history::ContactHistory>,
    /// Last movement pass's contact, retained for the next AI sensing phase.
    pub(crate) wall_contact: bool,
    pub(crate) wall_contact_location: Option<super::WallContact>,
    pub(crate) ground_contact_time: f32,
    /// Valid preceding experimental grip sample for one-tick normalization.
    /// Unsupported passes invalidate it; source comparisons leave it unused.
    pub(crate) grip_heading_sampled: bool,
    /// Fraction of an authored roughness period. Advances even when no burst
    /// can be applied, so leaving the surface never queues deferred kicks.
    pub(crate) roughness_phase: f64,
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

    pub fn java_bug_fixes(&self) -> bool {
        self.timing.java_bug_fixes
    }
    pub fn contact_history(&self) -> bool {
        self.timing.contact_history
    }
    pub fn begin_contact_history(
        &mut self,
        body: &super::Body,
        dynamics: &super::VehicleDynamics,
        grat: i32,
    ) -> Option<super::contact_history::Points> {
        if !self.contact_history() || self.elapsed() >= 1.0 {
            self.state.contact_history = None;
        }
        if self
            .state
            .contact_history
            .as_ref()
            .is_some_and(|h| !h.continues(body, dynamics, grat))
        {
            self.state.contact_history = None;
        }
        self.state.contact_history.as_ref().map(|history| {
            let mut previous = super::contact_history::rigid(body, dynamics, grat);
            history.apply(&mut previous, 1.0);
            previous
        })
    }
    pub fn apply_contact_history(&self, points: &mut super::contact_history::Points) {
        if let Some(history) = &self.state.contact_history {
            history.apply(points, (1.0 - self.elapsed()).max(0.0));
        }
    }
    pub fn finish_contact_history(
        &mut self,
        body: &super::Body,
        dynamics: &super::VehicleDynamics,
        grat: i32,
        projected: super::contact_history::Points,
    ) {
        self.state.contact_history = (self.contact_history() && self.elapsed() < 1.0)
            .then(|| {
                super::contact_history::ContactHistory::capture(body, dynamics, grat, projected)
            })
            .filter(|history| !history.is_empty());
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
        let elapsed = self.state.roughness_phase + f64::from(self.elapsed());
        let whole = elapsed.floor();
        self.state.roughness_phase = elapsed - whole;
        whole as u32
    }

    /// Preserve the source contact band, but do not let its projection erase
    /// an exterior probe's outward free travel when adapting the timestep.
    /// Actual penetration still resolves even while separating. Compare point
    /// travel, rather than post-grip velocity, because this operator acts on
    /// the already predicted geometry. See docs/contact-skin-clock.md.
    pub fn horizontal_contact(&self, height: f32, previous: f32, surface: f32) -> bool {
        super::chassis::horizontal_contact(height, surface)
            && (!self.experimental() || height >= surface || height >= previous)
    }

    /// Predict vertical travel from the velocity after the gravity kick.
    /// Experimental motion uses constant acceleration: `v_end*h - g*h²/2`.
    /// The reference path retains Java's original kick-then-drift ordering.
    pub fn vertical_displacement(&self, endpoint_velocity: f32, acceleration: f32) -> f32 {
        let h = self.elapsed();
        if self.experimental() {
            super::rates::accelerated_travel(endpoint_velocity, acceleration, h)
        } else {
            super::rates::integrate(endpoint_velocity, h)
        }
    }

    /// Extend the slope's authored retention `r = 1 - normal_y / divisor`
    /// over elapsed time. Solve both damping and its position-error target
    /// with constant gravity. Geometric projection stays unscaled in Mad.drive.
    /// [Source feedback](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1184).
    /// See docs/physics-model.md for the complete affine-controller contract.
    pub fn slope_feedback(
        &self,
        depth: f32,
        start_depth: f32,
        normal_y: f32,
        divisor: f32,
        acceleration: f32,
    ) -> f32 {
        if self.experimental() {
            super::slopes::velocity_correction(
                depth,
                start_depth,
                normal_y,
                divisor,
                acceleration,
                self.elapsed(),
            )
        } else {
            depth / divisor
        }
    }

    /// Existing authored per-update accumulation, converted only on the
    /// experimental path. Never use for contact impulses or geometric repairs.
    pub fn legacy_increment(&self, rate: f32) -> f32 {
        if self.experimental() {
            super::rates::integrate(rate, self.elapsed())
        } else {
            rate
        }
    }
    /// Independent per-tick angular noise accumulates as a random walk. Its
    /// variance, rather than each signed sample, is proportional to duration.
    pub fn random_walk_increment(&self, amount: f32) -> f32 {
        if self.experimental() {
            amount * libm::sqrtf(self.elapsed())
        } else {
            amount
        }
    }
    /// Convert consecutive grip samples to an authored-update heading change.
    /// Mad.txz is refreshed only by grip, so a sample after an unsupported gap
    /// instead retains the source's finite accumulated heading difference.
    /// [Penalty](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L702)
    /// and [supported-only sample](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L845).
    pub fn grip_heading_change(&mut self, amount: f32, supported: bool) -> f32 {
        let consecutive = supported && self.state.grip_heading_sampled;
        self.state.grip_heading_sampled = self.experimental() && supported;
        if self.experimental() && consecutive {
            amount / self.elapsed()
        } else {
            amount
        }
    }
    /// With bug fixes, bound an already integrated air-control change. The source
    /// tests the bound before adding/subtracting, allowing a tick-sized overshoot.
    pub fn air_growth(&self, value: f32) -> f32 {
        if self.java_bug_fixes() {
            value.min(20.0)
        } else {
            value
        }
    }
    pub fn air_release(&self, value: f32, floor: f32) -> f32 {
        if self.java_bug_fixes() {
            value.max(floor)
        } else {
            value
        }
    }
    pub fn elapsed(&self) -> f32 {
        self.timing.authored_dt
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
            self.state.skid_time += self.timing.authored_dt;
        } else {
            self.state.skid_time = 0.0;
        }
        self.state.skid_time as i32
    }
    pub fn decay_skid_counter(&mut self) -> i32 {
        self.state.skid_time = (self.state.skid_time - 2.0 * self.timing.authored_dt).max(0.0);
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
            steering = (steering - turn as f32 * self.timing.authored_dt).max(-36.0);
        }
        if left {
            steering = (steering + turn as f32 * self.timing.authored_dt).min(36.0);
        }
        if !left && !right {
            let rate = if speed.abs() < 10.0 {
                1.0
            } else {
                (turn * 2) as f32
            } * self.timing.authored_dt;
            steering = if steering.abs() <= rate {
                0.0
            } else {
                steering - steering.signum() * rate
            };
        }
        steering
    }
    pub fn integrate_angular_rate(&self, rate: f32) -> f32 {
        super::rates::integrate(rate, self.elapsed())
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
    pub fn record_wall_contact(&mut self, contact: Option<super::WallContact>) {
        self.state.wall_contact = contact.is_some();
        self.state.wall_contact_location = contact;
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
                step.add_ground_contact_time(step.elapsed());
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
                authored_dt: h,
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

#[cfg(test)]
mod grip_heading_tests {
    use super::*;

    #[test]
    fn consecutive_grip_samples_use_the_same_authored_turn_rate() {
        for h in [1.0_f32, 0.5, 0.125, 1.0 / 6.0] {
            let mut state = Integration::default();
            let mut step = MotionStep::new(
                Step {
                    authored_dt: h,
                    ..Step::SOURCE
                }
                .with_experimental_scaling(true),
                &mut state,
            );
            step.grip_heading_change(0.0, true);
            for rate in [-20.0_f32, -1.0, 0.0, 1.0, 20.0] {
                assert!((step.grip_heading_change(rate * h, true) - rate).abs() < 0.000_01);
            }
        }
    }

    #[test]
    fn first_grip_after_a_gap_keeps_the_finite_source_heading_error() {
        for h in [1.0_f32, 0.5, 0.125, 1.0 / 6.0] {
            let mut state = Integration::default();
            let mut step = MotionStep::new(
                Step {
                    authored_dt: h,
                    ..Step::SOURCE
                }
                .with_experimental_scaling(true),
                &mut state,
            );
            step.grip_heading_change(0.0, true);
            step.grip_heading_change(2.0, false);
            step.grip_heading_change(6.0, false);
            assert!(
                (step.grip_heading_change(10.0, true) - 10.0).abs() < f32::EPSILON,
                "a ten-degree turn accumulated without grip is not one fractional tick's rotation; h={h}"
            );
            assert!((step.grip_heading_change(2.0 * h, true) - 2.0).abs() < f32::EPSILON);
        }
    }

    #[test]
    fn authored_updates_and_ordinary_comparisons_preserve_source_differences() {
        for experimental in [false, true] {
            let mut state = Integration::default();
            let mut step = MotionStep::new(
                Step::SOURCE.with_experimental_scaling(experimental),
                &mut state,
            );
            for (amount, supported) in [(5.0, true), (15.0, false), (90.0, true), (-2.0, true)] {
                assert!(
                    (step.grip_heading_change(amount, supported) - amount).abs() < f32::EPSILON
                );
            }
        }
        let mut state = Integration::default();
        let mut step = MotionStep::new(Step::at(120), &mut state);
        for (amount, supported) in [(5.0, true), (15.0, false), (90.0, true), (-2.0, true)] {
            assert!((step.grip_heading_change(amount, supported) - amount).abs() < f32::EPSILON);
        }
        assert!(!state.grip_heading_sampled);
    }
}

#[cfg(test)]
mod policy_tests {
    use super::*;

    #[test]
    fn scaling_alone_never_clamps_source_air_control() {
        for h in [1.0, 0.25] {
            for scaling in [false, true] {
                for fixes in [false, true] {
                    let mut state = Integration::default();
                    let timing = Step {
                        authored_dt: h,
                        ..Step::SOURCE
                    }
                    .with_experimental_scaling(scaling)
                    .with_java_bug_fixes(fixes);
                    let step = MotionStep::new(timing, &mut state);
                    let growth = if fixes { 20.0 } else { 20.5 };
                    let release = if fixes { 0.0 } else { -0.5 };
                    assert!((step.air_growth(20.5) - growth).abs() < f32::EPSILON);
                    assert!((step.air_release(-0.5, 0.0) - release).abs() < f32::EPSILON);
                }
            }
        }
    }
}
