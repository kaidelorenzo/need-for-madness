//! Isolated single-vehicle rollouts through the production movement/stunt solver.
//!
//! Includes static terrain, contact, damage, actuator state and copied randomness.
//! Other vehicles and repair-ring awards are not predicted. Race-aware AI rollouts
//! additionally advance private checkpoint progress through the production rules.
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
    /// A checked command's precondition. Graphics and the shared random stream
    /// are excluded; their physical consequences invalidate the next command.
    pub(crate) fn key(self) -> u64 {
        let mut digest = crate::digest::Digest::new();
        crate::digest::digest_body_motion(&mut digest, self.body);
        crate::digest::digest_dynamics(&mut digest, self.dynamics);
        crate::digest::digest_integration(&mut digest, self.integration);
        digest.finish()
    }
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
        self.advance(input);
        self.finish();
    }
    pub(crate) fn step_race(
        &mut self,
        input: Input,
        progress: &mut crate::race::Progress,
        frame: u32,
    ) {
        self.advance(input);
        crate::rules::advance_progress(progress, &self.body, &self.dynamics, self.track, frame);
        self.finish();
    }
    fn advance(&mut self, input: Input) {
        crate::legacy_physics::advance_motion(
            &mut self.dynamics,
            &mut self.body,
            input,
            self.spec,
            &self.track.trackers,
            &mut self.random,
            &mut MotionStep::new(self.timing, &mut self.integration),
        );
    }
    fn finish(&mut self) {
        crate::legacy_physics::finish_stunts(
            &mut self.dynamics,
            &mut self.body,
            self.spec,
            self.timing,
            &mut self.integration,
        );
    }
    pub(crate) fn source(&self) -> MotionSource<'_> {
        MotionSource {
            body: &self.body,
            dynamics: &self.dynamics,
            integration: &self.integration,
            random: &self.random,
            timing: self.timing,
        }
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
    /// Source contact anchors in canonical coordinates. Swept safety checks
    /// follow these finite points, independently of chassis-center comfort space.
    pub(crate) fn contact_points(&self) -> [[f32; 3]; 4] {
        let [x, y, z] =
            crate::legacy_physics::contact_points(&self.body, &self.dynamics, self.spec);
        std::array::from_fn(|k| [x[k], 250.0 - y[k], -z[k]])
    }
    #[must_use]
    pub fn position(&self) -> [f32; 3] {
        [self.body.x, 250.0 - self.body.y, -self.body.z]
    }
}

#[cfg(test)]
mod tests;
