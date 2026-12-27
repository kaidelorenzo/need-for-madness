//! Rust port of the original vehicle solver. No game loop, I/O or networking.
//! Java names stay inside this boundary; ECS orchestration lives in `race`.
mod adaptation;
mod chassis;
mod collision;
#[cfg(test)]
pub(crate) mod collision_trace;
mod contact_history;
mod damage;
#[cfg(test)]
pub(crate) mod decay;
#[cfg(test)]
pub(crate) mod follow_up;
#[cfg(test)]
pub(crate) mod fractional;
mod impacts;

mod movement;
mod random;
mod rates;
mod slopes;
mod stunts;
mod trig;
mod walls;
pub use adaptation::Integration;
#[cfg(test)]
pub(crate) use adaptation::{CarContacts, CarImpact};
pub(crate) use adaptation::{MotionStep, PhysicsOptions, Step};
#[cfg(test)]
pub(crate) use collision::collide;
pub(crate) use collision::collide_with_history;
pub use movement::{Body, CarSpec, FaceWear, Geometry, Mad as VehicleDynamics, TORNADO, Tracker};
pub(crate) use movement::{
    material_covers, support_contains, support_seam_height_and_span, support_seam_pair,
    surface_skid,
};
pub use random::PhysicsRandom;
pub use stunts::StuntProgress;
pub(crate) use trig::{cos, sin};
pub use walls::WallContact;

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
    dynamics.stunts(body, spec, integration.wall_contact, step, integration);
}

/// Read-only rigid contact anchors, using the source constructor and current
/// contact offset. Prediction consumers must not replace these with a radius.
pub(crate) fn contact_points(
    body: &Body,
    dynamics: &VehicleDynamics,
    spec: CarSpec,
) -> [[f32; 4]; 3] {
    chassis::wheel_points(
        body.geometry,
        if dynamics.capsized {
            spec.flipy + dynamics.squash
        } else {
            body.geometry.grat
        },
        chassis::Orientation {
            heading: body.xz,
            roll: dynamics.pxy,
            pitch: dynamics.pzy,
        },
        [body.x, body.y, body.z],
    )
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
    dynamics.face_wear = std::sync::Arc::default();
    dynamics.cntdest = 0;
    dynamics.dest = false;
    integration.destruction_time = 0.0;
    integration.contact_history = None;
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
    /// Wheel velocity response channel in legacy axes/units per authored update.
    /// Zero is stationary in every physics mode.
    /// # Panics
    /// Panics if `wheel` is outside 0..4.
    #[must_use]
    pub fn wheel_motion_velocity(&self, wheel: usize) -> [f32; 3] {
        [self.scx[wheel], self.scy[wheel], self.scz[wheel]]
    }
    /// Mean passive wheel motion in legacy axes/units per authored update.
    /// Commanded trick translation is composed separately.
    #[must_use]
    pub fn motion_velocity(&self) -> [f32; 3] {
        self.wheel_velocity_sum().map(|v| v / 4.0)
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

#[cfg(test)]
mod slope_response_tests;

#[cfg(test)]
mod finite_support_tests;

#[cfg(test)]
mod floor_reconstruction_tests;

#[cfg(test)]
mod contact_direction_tests;

#[cfg(test)]
mod origin_drift_tests;

#[cfg(test)]
mod ground_snap_tests;

#[cfg(test)]
mod candidate_repair_tests;

#[cfg(test)]
mod contact_skin_tests;

#[cfg(test)]
mod free_rotation_tests;

#[cfg(all(test, feature = "legacy-oracle"))]
mod recovery_tests;
