//! Isolated single-vehicle rollouts through the production movement/stunt solver.
//!
//! Includes static terrain, contact, damage, actuator state and copied randomness.
//! Other vehicles, checkpoint rules and repair-ring awards are not predicted.
use crate::{
    input::Input,
    legacy_physics::{
        Body, CarSpec, Integration, MotionStep, PhysicsRandom, Step, VehicleDynamics,
    },
    race::Track,
};

#[derive(Clone, Copy)]
pub(crate) struct MotionSource<'a> {
    pub body: &'a Body,
    pub dynamics: &'a VehicleDynamics,
    pub integration: &'a Integration,
    pub random: &'a PhysicsRandom,
    pub timing: Step,
}
impl MotionSource<'_> {
    pub fn capture(self, track: &Track, spec: CarSpec) -> MotionForecast<'_> {
        MotionForecast {
            body: self.body.clone(),
            dynamics: self.dynamics.clone(),
            integration: self.integration.clone(),
            random: self.random.clone(),
            timing: self.timing,
            track,
            spec,
        }
    }
}

/// Cloning forks a prediction. Mutable state/randomness are private to each
/// branch; immutable terrain and copy-on-write polygon geometry are shared.
#[derive(Clone)]
pub struct MotionForecast<'a> {
    body: Body,
    dynamics: VehicleDynamics,
    integration: Integration,
    random: PhysicsRandom,
    timing: Step,
    track: &'a Track,
    spec: CarSpec,
}
impl MotionForecast<'_> {
    /// Advance exactly one configured physics tick, without running any AI.
    pub fn step(&mut self, input: Input) {
        crate::legacy_physics::advance_motion(
            &mut self.dynamics,
            &mut self.body,
            input,
            self.spec,
            &self.track.trackers,
            &mut self.random,
            &mut MotionStep::new(self.timing, &mut self.integration),
        );
        crate::legacy_physics::finish_stunts(
            &mut self.dynamics,
            &mut self.body,
            self.spec,
            self.timing,
            &mut self.integration,
        );
    }
    #[must_use]
    pub fn body(&self) -> &Body {
        &self.body
    }
    #[must_use]
    pub fn dynamics(&self) -> &VehicleDynamics {
        &self.dynamics
    }
    #[must_use]
    pub fn integration(&self) -> &Integration {
        &self.integration
    }
    #[must_use]
    pub fn wall_contact(&self) -> bool {
        self.integration.wall_contact
    }
    #[must_use]
    pub fn position(&self) -> [f32; 3] {
        [self.body.x, 250.0 - self.body.y, -self.body.z]
    }
}

#[cfg(test)]
mod tests;
