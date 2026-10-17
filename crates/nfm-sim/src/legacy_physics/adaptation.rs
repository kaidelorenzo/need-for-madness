//! Fixed-step conversion at the Java boundary. Velocities retain legacy units.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::float_cmp
)]

#[derive(Clone, Copy)]
pub(crate) struct Step {
    pub scale: f32,
    pub legacy_event: bool,
}
impl Step {
    pub const LEGACY: Self = Self {
        scale: 1.0,
        legacy_event: true,
    };
    pub fn at(frame: u32, hz: u32) -> Self {
        let numerator = u64::from(crate::race::LEGACY_UPDATE_NUMERATOR);
        let denominator = u64::from(hz) * u64::from(crate::race::LEGACY_UPDATE_DENOMINATOR);
        Self {
            scale: crate::race::LEGACY_UPDATES_PER_SECOND / hz as f32,
            legacy_event: (u64::from(frame) + 1) * numerator / denominator
                > u64::from(frame) * numerator / denominator,
        }
    }

    pub fn exact_legacy(self) -> bool {
        self.scale == Self::LEGACY.scale
    }
}

#[cfg(test)]
mod tests {
    use super::Step;

    #[test]
    fn event_clock_matches_the_original_timing_target_at_arbitrary_rates() {
        for hz in [30, 59, 60, 120, 144, 240] {
            let events = (0..hz * 53)
                .filter(|&frame| Step::at(frame, hz).legacy_event)
                .count();
            assert_eq!(events, 1_100, "{hz} Hz");
        }
    }
}
/// Fractional coordinates and angular increments that Java's integer fields cannot hold.
/// These are physical integration state, not presentation interpolation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Integration {
    pub(crate) position: [f32; 3],
    pub(crate) wheels: [[f32; 4]; 3],
    pub(crate) angles: [f32; 10],
    pub(crate) contacts: Vec<bool>,
    pub(crate) wall_contacts: Vec<bool>,
    pub(crate) next_wall_contacts: Vec<bool>,
    pub(crate) wall_contact: bool,
    pub(crate) steering: f32,
    pub(crate) steering_initialized: bool,
    pub(crate) previous_heading: f32,
    pub(crate) heading_initialized: bool,
    pub(crate) ground_contact_time: f32,
    pub(crate) stunt_remainder: [f32; 2],
    pub(crate) stunt_surface_time: f32,
    pub(crate) stunt_landing_time: f32,
    pub(crate) capsized_time: f32,
    pub(crate) power_boost_remainder: f32,
    pub(crate) destruction_time: f32,
}
impl Integration {
    pub(crate) fn continuous_position(&self, body: &super::Body) -> [f32; 3] {
        [
            body.x as f32 + self.position[Coordinate::X as usize],
            body.y as f32 + self.position[Coordinate::Y as usize],
            body.z as f32 + self.position[Coordinate::Z as usize],
        ]
    }

    pub(crate) fn continuous_heading(&self, body: &super::Body) -> f32 {
        body.xz as f32
            + self.angles[AngularRate::AirYaw as usize]
            + self.angles[AngularRate::Heading as usize]
            + self.angles[AngularRate::WheelTorque as usize]
    }

    pub(crate) fn continuous_attitude(&self, dynamics: &super::VehicleDynamics) -> [f32; 2] {
        [
            dynamics.pxy as f32
                + self.angles[AngularRate::AirRoll as usize]
                + self.angles[AngularRate::ConstraintRoll as usize],
            dynamics.pzy as f32
                + self.angles[AngularRate::AirPitch as usize]
                + self.angles[AngularRate::ConstraintPitch as usize],
        ]
    }

    pub(crate) fn continuous_motion_heading(&self, dynamics: &super::VehicleDynamics) -> f32 {
        dynamics.cxz as f32 + self.angles[AngularRate::MotionHeading as usize]
    }

    pub(crate) fn angle(&mut self, slot: usize, value: f32, scale: f32) -> i32 {
        if scale == 1.0 {
            return value as i32;
        }
        let value = value * scale + self.angles[slot];
        let whole = value as i32;
        self.angles[slot] = value - whole as f32;
        whole
    }
    pub(crate) fn coordinate(&mut self, slot: usize, value: f32, scale: f32) -> i32 {
        if scale == 1.0 {
            return value as i32;
        }
        let value = value + self.position[slot];
        let whole = value as i32;
        self.position[slot] = value - whole as f32;
        whole
    }
}

/// Stable slots in the rollback encoding; names describe integration roles.
pub(crate) enum AngularRate {
    AirPitch,
    AirYaw,
    AirRoll,
    Heading,
    WheelTorque,
    ConstraintPitch,
    ConstraintRoll,
    MotionHeading,
    VisualPitch,
    VisualRoll,
}
pub(crate) enum Coordinate {
    X,
    Y,
    Z,
}

/// Adapt one fixed step to the Java solver's units and discrete cadence.
/// Policy and fractional bookkeeping live here; source formulas stay in movement.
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
    pub fn legacy_event(&self) -> bool {
        self.timing.legacy_event
    }
    pub fn exact_legacy(&self) -> bool {
        self.timing.exact_legacy()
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
    pub fn add_destruction_time(&mut self, amount: f32) -> f32 {
        self.state.destruction_time += amount;
        self.state.destruction_time
    }
    pub fn clear_destruction_time(&mut self) {
        self.state.destruction_time = 0.0;
    }
    pub fn steering(
        &mut self,
        current: i32,
        turn: i32,
        speed: f32,
        left: bool,
        right: bool,
    ) -> i32 {
        if !self.state.steering_initialized {
            self.state.steering = current as f32;
            self.state.steering_initialized = true;
        }
        if right {
            self.state.steering =
                (self.state.steering - turn as f32 * self.timing.scale).max(-36.0);
        }
        if left {
            self.state.steering = (self.state.steering + turn as f32 * self.timing.scale).min(36.0);
        }
        if !left && !right {
            let rate = if speed.abs() < 10.0 {
                1.0
            } else {
                (turn * 2) as f32
            } * self.timing.scale;
            if self.state.steering.abs() <= rate {
                self.state.steering = 0.0;
            } else {
                self.state.steering -= self.state.steering.signum() * rate;
            }
        }
        self.state.steering as i32
    }
    pub fn angle(&mut self, role: AngularRate, value: f32) -> i32 {
        self.state.angle(role as usize, value, self.timing.scale)
    }
    pub fn coordinate(&mut self, axis: Coordinate, value: f32) -> i32 {
        self.state
            .coordinate(axis as usize, value, self.timing.scale)
    }
    /// Apply a time-scaled positional correction after a coordinate has already
    /// been integrated this tick, preserving its existing fractional remainder.
    pub fn coordinate_delta(&mut self, axis: Coordinate, coordinate: &mut i32, delta: f32) {
        if self.exact_legacy() {
            *coordinate += delta as i32;
            return;
        }
        let slot = axis as usize;
        let value = self.state.position[slot] + delta;
        let whole = value as i32;
        self.state.position[slot] = value - whole as f32;
        *coordinate += whole;
    }
    pub fn heading_change(&mut self, previous: i32, heading: i32) -> f32 {
        let heading = heading as f32
            + self.state.angles[AngularRate::Heading as usize]
            + self.state.angles[AngularRate::WheelTorque as usize];
        if !self.state.heading_initialized {
            self.state.previous_heading = previous as f32;
            self.state.heading_initialized = true;
        }
        self.state.previous_heading - heading
    }
    pub fn retain_heading(&mut self, heading: i32) {
        self.state.previous_heading = heading as f32
            + self.state.angles[AngularRate::Heading as usize]
            + self.state.angles[AngularRate::WheelTorque as usize];
    }
    pub fn apply_wheel_offsets(&self, x: &mut [f32; 4], y: &mut [f32; 4], z: &mut [f32; 4]) {
        for k in 0..4 {
            x[k] += self.state.wheels[0][k];
            y[k] += self.state.wheels[1][k];
            z[k] += self.state.wheels[2][k];
        }
    }
    pub fn retain_wheel_offsets(
        &mut self,
        body: &super::Body,
        dynamics: &super::VehicleDynamics,
        ground_offset: i32,
        wheels: [[f32; 4]; 3],
    ) {
        if self.exact_legacy() || dynamics.wtouch || dynamics.mtouch {
            self.state.wheels = [[0.0; 4]; 3];
            return;
        }
        // Ground contact is a rigid constraint solved on every tick. Airborne
        // displacement instead relaxes continuously; neither path depends on a
        // synthetic legacy-event boundary.
        let carry = (-self.timing.scale).exp();
        let mut x = std::array::from_fn(|k| (body.geometry.keyx[k] + body.x) as f32);
        let mut y = [(ground_offset + body.y) as f32; 4];
        let mut z = std::array::from_fn(|k| (body.geometry.keyz[k] + body.z) as f32);
        super::movement::rot(&mut x, &mut y, body.x, body.y, dynamics.pxy);
        super::movement::rot(&mut y, &mut z, body.y, body.z, dynamics.pzy);
        super::movement::rot(&mut x, &mut z, body.x, body.z, body.xz);
        self.state.wheels = [
            std::array::from_fn(|k| (wheels[0][k] - x[k]) * carry),
            std::array::from_fn(|k| (wheels[1][k] - y[k]) * carry),
            std::array::from_fn(|k| (wheels[2][k] - z[k]) * carry),
        ];
    }
    pub fn record_wall_contact(&mut self, contact: bool) {
        self.state.wall_contact |= contact;
    }
    pub fn begin_wall_contacts(&mut self, trackers: usize) {
        let contacts = trackers.saturating_mul(8);
        self.state.wall_contacts.resize(contacts, false);
        self.state.next_wall_contacts.resize(contacts, false);
        self.state.next_wall_contacts.fill(false);
    }
    pub fn enter_wall_contact(&mut self, contact: usize) -> bool {
        self.state.next_wall_contacts[contact] = true;
        !self.state.wall_contacts[contact]
    }
    pub fn wall_contact_active(&self, contact: usize) -> bool {
        self.state.wall_contacts[contact]
    }
    pub fn retain_wall_contact(&mut self, contact: usize) {
        self.state.next_wall_contacts[contact] = true;
    }
    pub fn finish_wall_contacts(&mut self) {
        std::mem::swap(
            &mut self.state.wall_contacts,
            &mut self.state.next_wall_contacts,
        );
    }
}
