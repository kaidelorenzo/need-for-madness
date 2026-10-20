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

#[derive(Clone, Copy)]
pub(crate) struct Step {
    pub scale: f32,
}

impl Step {
    pub const SOURCE: Self = Self { scale: 1.0 };

    pub fn at(hz: u32) -> Self {
        Self {
            scale: crate::race::LEGACY_UPDATES_PER_SECOND / hz as f32,
        }
    }
}

/// Elapsed-time state which has no natural home in a single source counter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Integration {
    pub(crate) wall_contact: bool,
    pub(crate) wall_speed_reconciliation: bool,
    pub(crate) previous_heading: f32,
    pub(crate) heading_initialized: bool,
    pub(crate) ground_contact_time: f32,
    pub(crate) skid_time: f32,
    pub(crate) stunt_surface_time: f32,
    pub(crate) stunt_landing_time: f32,
    pub(crate) capsized_time: f32,
    pub(crate) power_boost_remainder: f32,
    pub(crate) destruction_time: f32,
    pub(crate) rough_cooldown: f32,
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

    pub fn scale(&self) -> f32 {
        self.timing.scale
    }

    /// A ready rough surface kicks immediately on full support. Subsequent
    /// four-kick bursts have an authored-time cooldown, including time airborne.
    /// Inactive time cannot accumulate a backlog of impulses.
    pub fn rough_bursts(&mut self, eligible: bool) -> u32 {
        let mut count = 0;
        if eligible {
            while self.state.rough_cooldown <= 0.0 {
                self.state.rough_cooldown += 1.0;
                count += 1;
            }
            self.state.rough_cooldown -= self.timing.scale;
        } else {
            self.state.rough_cooldown = (self.state.rough_cooldown - self.timing.scale).max(0.0);
        }
        count
    }

    pub fn is_source_step(&self) -> bool {
        self.timing.scale.to_bits() == 1.0_f32.to_bits()
    }

    /// Evaluate a source probability on every fixed tick while preserving its
    /// elapsed-time rate. `threshold` is Java's `random() > threshold` value.
    pub fn random_above(&self, rng: &mut super::PhysicsRandom, threshold: f64) -> bool {
        if self.is_source_step() {
            return f64::from(rng.random()) > threshold;
        }
        // Medium.random has ten equally spaced results (0.0 through 0.9), so
        // derive the source event rate from those actual bins. At high tick
        // rates the adjusted chance can be below 0.1; adapted_random supplies
        // enough resolution for that event to remain possible.
        let source_probability = source_probability_above(threshold);
        let probability = 1.0 - libm::pow(1.0 - source_probability, f64::from(self.timing.scale));
        rng.adapted_random() < probability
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
    /// Extend Mad.drive's instantaneous wall-speed reconciliation over elapsed
    /// time. Repeating the full assignment at finer tick rates otherwise
    /// suppresses acceleration once per configured tick during wall contact.
    pub fn reconcile_wall_speed(&self, current: f32, projected: f32) -> f32 {
        if self.is_source_step() {
            projected
        } else {
            current + (projected - current) * self.timing.scale.min(1.0)
        }
    }
    /// Java narrows derived angles, target velocities and chassis coordinates
    /// at these call sites. Keep that narrowing in reference execution; live
    /// configured steps retain fractions rather than losing sub-tick motion.
    pub fn source_integer(&self, value: f32) -> f32 {
        if self.is_source_step() {
            value as i32 as f32
        } else {
            value
        }
    }
    /// Preserve Java's direct double-to-int conversion for inverse trig.
    pub fn source_double_integer(&self, value: f64) -> f32 {
        if self.is_source_step() {
            value as i32 as f32
        } else {
            value as f32
        }
    }
    /// Continuous extension of Java's increment-then-rotate air controls.
    /// Like gravity, retain the source half-step offset while integrating the
    /// changing rate over the actual interval. Initial control engagement is
    /// an immediate jump and belongs in `previous`, not in the rate change.
    pub fn control_angle(&self, previous: f32, current: f32) -> f32 {
        if self.is_source_step() {
            return current;
        }
        current * self.timing.scale + (current - previous) * (1.0 - self.timing.scale) * 0.5
    }
    pub fn heading_change(&mut self, previous: f32, heading: f32) -> f32 {
        if !self.state.heading_initialized {
            self.state.previous_heading = previous;
            self.state.heading_initialized = true;
        }
        self.state.previous_heading - heading
    }
    pub fn retain_heading(&mut self, heading: f32) {
        self.state.previous_heading = heading;
    }
    pub fn record_wall_contact(&mut self, contact: bool) {
        self.state.wall_contact |= contact;
    }
    pub fn arm_wall_speed_reconciliation(&mut self) {
        self.state.wall_speed_reconciliation = true;
    }
    pub fn take_wall_speed_reconciliation(&mut self) -> bool {
        std::mem::take(&mut self.state.wall_speed_reconciliation)
    }
}

fn source_probability_above(threshold: f64) -> f64 {
    // Medium.random returns binary32 tenths, promoted to double by Java's
    // comparison. In particular 0.8_f32 > 0.8_f64 and 0.6_f32 > 0.6_f64.
    let successful_bins = (0_u8..10)
        .filter(|digit| f64::from(f32::from(*digit) / 10.0) > threshold)
        .count();
    successful_bins as f64 / 10.0
}

/// Inverse of the configured drive target, including its vertical component.
/// Repeated support acquisition must not turn slope pitch into repeated drag.
/// Source execution retains [Mad.drive's horizontal-only reconstruction](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L854).
/// See `docs/ramp-speed.md` for the sampling-frequency justification.
pub(super) fn supported_speed(velocity: [f32; 3], heading: f32, pitch: f32) -> f32 {
    use super::trig::{cos, sin};
    let forward = [
        -sin(heading) * cos(pitch),
        -sin(pitch),
        cos(heading) * cos(pitch),
    ];
    let numerator = velocity
        .into_iter()
        .zip(forward)
        .map(|(v, axis)| v * axis)
        .sum::<f32>();
    // Interpolated sine/cosine pairs need not have exactly unit length.
    let denominator = forward.into_iter().map(|axis| axis * axis).sum::<f32>();
    numerator / denominator
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn support_reconciliation_is_stable_under_repeated_acquisition_on_a_slope() {
        use super::super::trig::{cos, sin};
        for heading in [-180.0, -47.25, 0.0, 73.7, 180.0] {
            for pitch in [-180.0, -85.0, -35.5, 0.0, 35.5, 85.0, 180.0] {
                for expected in [-282.0_f32, -30.0, 0.0, 30.0, 282.0] {
                    let forward = [
                        -sin(heading) * cos(pitch),
                        -sin(pitch),
                        cos(heading) * cos(pitch),
                    ];
                    let mut speed = expected;
                    for _ in 0..100 {
                        speed = supported_speed(forward.map(|axis| speed * axis), heading, pitch);
                    }
                    assert!(
                        (speed - expected).abs() < 0.02,
                        "heading={heading}, pitch={pitch}: {speed} vs {expected}"
                    );
                }
            }
        }
        // Flat-road sideways motion and vertical landing impact must not be
        // converted to forward drive speed; backward motion retains its sign.
        assert!(supported_speed([200.0, -300.0, 0.0], 0.0, 0.0).abs() < 0.001);
        assert!((supported_speed([200.0, 300.0, -150.0], 0.0, 0.0) + 150.0).abs() < 0.001);
    }

    #[test]
    fn rough_burst_frequency_depends_on_elapsed_time_not_tick_rate() {
        // 53 seconds contain exactly 1,100 authored updates, each with four
        // kicks. Allow only floating-point boundary rounding.
        for hz in [20, 30, 59, 60, 120, 144, 240] {
            let mut integration = Integration::default();
            let mut bursts = 0;
            for _ in 0..hz * 53 {
                let mut step = MotionStep::new(Step::at(hz), &mut integration);
                bursts += step.rough_bursts(true);
            }
            assert!(
                (i64::from(bursts) - 1100).abs() <= 1,
                "{hz} Hz: {bursts} bursts"
            );
            assert!(
                integration.rough_cooldown > -Step::at(hz).scale
                    && integration.rough_cooldown <= 1.0
            );
        }
    }

    #[test]
    fn rough_cooldown_expires_in_air_without_banking_impulses() {
        for hz in [20, 30, 59, 60, 120, 144, 240] {
            let mut integration = Integration::default();
            let mut step = MotionStep::new(Step::at(hz), &mut integration);
            assert_eq!(step.rough_bursts(true), 1, "first supported tick");
            for _ in 0..hz * 10 {
                assert_eq!(step.rough_bursts(false), 0, "airborne tick");
            }
            assert_eq!(step.rough_bursts(true), 1, "no airborne backlog");
        }
    }

    #[test]
    fn elapsed_probabilities_preserve_java_float_promotion() {
        assert!((source_probability_above(0.8) - 0.2).abs() < f64::EPSILON);
        assert!((source_probability_above(0.6) - 0.4).abs() < f64::EPSILON);
        assert!((source_probability_above(0.65) - 0.3).abs() < f64::EPSILON);
    }

    #[test]
    fn inverse_trig_reference_narrows_double_before_float_rounding() {
        let mut integration = Integration::default();
        let step = MotionStep::new(Step::SOURCE, &mut integration);
        assert!((step.source_double_integer(1.999_999_999) - 1.0).abs() < f32::EPSILON);
        assert!((step.source_double_integer(-1.999_999_999) + 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn growing_and_decaying_controls_match_a_source_update_when_partitioned() {
        for rate in [-2.0, -0.5, 0.5, 2.0] {
            for partitions in [1, 2, 3, 6, 12] {
                let mut integration = Integration::default();
                let dt = 1.0 / partitions as f32;
                let step = MotionStep::new(Step { scale: dt }, &mut integration);
                let mut current = 7.0;
                let mut angle = 0.0;
                for _ in 0..partitions {
                    let previous = current;
                    current += rate * dt;
                    angle += step.control_angle(previous, current);
                }
                assert!(
                    (angle - (7.0 + rate)).abs() < 0.0001,
                    "rate {rate}, {partitions} partitions: {angle}"
                );
            }
        }
    }
}
