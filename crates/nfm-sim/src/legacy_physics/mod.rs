//! Rust port of the original vehicle solver. No game loop, I/O or networking.
//! Java names stay inside this boundary; ECS orchestration lives in `race`.
mod adaptation;
mod chassis;
mod collision;
mod damage;
mod movement;
mod random;
mod stunts;
mod trig;
mod walls;
pub use adaptation::Integration;
pub(crate) use adaptation::{MotionStep, PhysicsOptions, Step};
pub(crate) use collision::collide;
pub use movement::{Body, CarSpec, Geometry, Mad as VehicleDynamics, TORNADO, Tracker};
pub use random::PhysicsRandom;
pub(crate) use trig::{cos, sin};

/// Invoke the port at the movement boundary, retaining adaptation state separately.
#[allow(clippy::too_many_arguments)]
pub(crate) fn advance_motion(
    dynamics: &mut VehicleDynamics,
    body: &mut Body,
    input: crate::input::Input,
    spec: CarSpec,
    trackers: &[Tracker],
    random: &mut PhysicsRandom,
    step: &mut MotionStep<'_>,
) {
    let contact = dynamics.advance_motion(input, body, spec, trackers, random, step);
    step.record_wall_contact(contact);
}

pub(crate) fn finish_stunts(
    dynamics: &mut VehicleDynamics,
    body: &mut Body,
    spec: CarSpec,
    step: Step,
    integration: &mut Integration,
) {
    dynamics.stunts(
        body,
        spec,
        integration.wall_contact,
        step.scale,
        integration,
    );
}

/// Physical reset from Java's repair path; race limits and entry latches belong to rules.
pub(crate) fn repair_vehicle(
    dynamics: &mut VehicleDynamics,
    body: &mut Body,
    integration: &mut Integration,
    pristine: &std::sync::Arc<[crate::model::Polygon]>,
) {
    dynamics.squash = 0;
    dynamics.nbsq = 0;
    dynamics.hitmag = 0;
    dynamics.cntdest = 0;
    dynamics.dest = false;
    integration.destruction_time = 0.0;
    integration.drive_reconciliation = None;
    body.polygons = pristine.clone();
}

impl VehicleDynamics {
    #[must_use]
    pub fn is_destroyed(&self) -> bool {
        self.dest
    }
    #[must_use]
    pub fn damage_magnitude(&self) -> i32 {
        self.hitmag
    }
    /// Wheel motion in legacy axes/units per authored update, correcting the
    /// stored gravity rate when experimental scaling is enabled.
    /// # Panics
    /// Panics if `wheel` is outside 0..4.
    #[must_use]
    pub fn wheel_motion_velocity(&self, wheel: usize, experimental_scaling: bool) -> [f32; 3] {
        let timing = Step::SOURCE.with_experimental_scaling(experimental_scaling);
        [
            self.scx[wheel],
            timing.gravity_motion_rate(self.scy[wheel], 7.0),
            self.scz[wheel],
        ]
    }
    /// Mean wheel motion in legacy axes/units per authored update. Unlike the
    /// stored rate sum, its vertical component is the gravity curve's derivative.
    #[must_use]
    pub fn motion_velocity(&self, experimental_scaling: bool) -> [f32; 3] {
        let mut velocity = self.wheel_velocity_sum().map(|v| v / 4.0);
        let timing = Step::SOURCE.with_experimental_scaling(experimental_scaling);
        velocity[1] = timing.gravity_motion_rate(velocity[1], 7.0);
        velocity
    }
    /// World-axis wheel velocity sums, retaining Java's left-to-right arithmetic.
    #[must_use]
    pub fn wheel_velocity_sum(&self) -> [f32; 3] {
        [
            self.scx[0] + self.scx[1] + self.scx[2] + self.scx[3],
            self.scy[0] + self.scy[1] + self.scy[2] + self.scy[3],
            self.scz[0] + self.scz[1] + self.scz[2] + self.scz[3],
        ]
    }
}

impl Body {
    /// Translate solver coordinates into the canonical gameplay/presentation world.
    #[must_use]
    pub fn world_pose(&self) -> crate::world::WorldPose {
        crate::world::WorldPose {
            position: [self.x, 250.0 - self.y, -self.z],
            yaw: self.xz,
            pitch: self.zy,
            roll: -self.xy,
        }
    }
}

#[cfg(test)]
mod experimental_tests;

#[cfg(all(test, feature = "legacy-oracle"))]
mod wall_source_tests;

#[cfg(all(test, feature = "legacy-oracle"))]
mod landing_oracle_tests;

#[cfg(test)]
pub(crate) mod contact_trace;
