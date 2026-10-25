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
    /// Last movement pass's contact, retained for the next AI sensing phase.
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
        // Configured turning demand is an angular rate: sample every motion
        // update, including flight, so landing does not divide an entire air
        // turn by one small timestep. Source execution retains Java's last
        // supported heading instead of this adjacent-update sample.
        let previous = if self.is_source_step() || !self.state.heading_initialized {
            previous
        } else {
            self.state.previous_heading
        };
        self.state.previous_heading = heading;
        self.state.heading_initialized = true;
        previous - heading
    }
    pub fn record_wall_contact(&mut self, contact: bool) {
        self.state.wall_contact = contact;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flight_turn_is_not_treated_as_a_single_tick_of_turning_on_landing() {
        for timing in [
            Step::SOURCE,
            Step::at(20),
            Step::at(21),
            Step::at(120),
            Step::at(240),
        ] {
            let mut state = Integration::default();
            let mut legacy_heading = 0.0;
            for frame in 0..100 {
                let heading = frame as f32 * timing.scale;
                let change =
                    MotionStep::new(timing, &mut state).heading_change(legacy_heading, heading);
                // Supported, then a long unsupported turn, then supported again.
                let supported = !(10..90).contains(&frame);
                if frame == 90 {
                    if timing.scale.to_bits() == 1.0_f32.to_bits() {
                        assert!(
                            (change + 81.0).abs() < 0.001,
                            "Java retains accumulated turn"
                        );
                    } else {
                        assert!(
                            (change / timing.scale + 1.0).abs() < 0.001,
                            "configured grip must see the adjacent angular rate"
                        );
                    }
                }
                if supported {
                    legacy_heading = heading;
                }
            }
        }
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
