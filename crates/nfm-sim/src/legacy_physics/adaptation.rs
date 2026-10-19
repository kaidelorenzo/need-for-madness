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
    pub(crate) previous_heading: f32,
    pub(crate) heading_initialized: bool,
    pub(crate) ground_contact_time: f32,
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

    pub fn scale(&self) -> f32 {
        self.timing.scale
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
        let successful_bins = (0..10)
            .filter(|digit| f64::from(*digit) / 10.0 > threshold)
            .count();
        let source_probability = successful_bins as f64 / 10.0;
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
