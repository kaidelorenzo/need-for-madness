//! Fixed-step conversion at the Java boundary. Velocities retain legacy units.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::float_cmp
)]

#[derive(Clone, Copy)]
pub(crate) struct Step {
    pub scale: f32,
    pub legacy_tick: bool,
    pub legacy_start: bool,
}
impl Step {
    pub const LEGACY: Self = Self {
        scale: 1.0,
        legacy_tick: true,
        legacy_start: true,
    };
    pub fn at(frame: u32, hz: u32) -> Self {
        Self {
            scale: 30.0 / hz as f32,
            legacy_start: frame == 0
                || u64::from(frame) * 30 / u64::from(hz)
                    > (u64::from(frame) - 1) * 30 / u64::from(hz),
            legacy_tick: (u64::from(frame) + 1) * 30 / u64::from(hz)
                > u64::from(frame) * 30 / u64::from(hz),
        }
    }
}
/// Fractional coordinates and angular increments that Java's integer fields cannot hold.
/// These are physical integration state, not presentation interpolation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Integration {
    pub(crate) position: [f32; 3],
    pub(crate) wheels: [[f32; 4]; 3],
    pub(crate) angles: [f32; 5],
    pub(crate) contacts: Vec<bool>,
    pub(crate) wall_contact: bool,
    pub(crate) support: [bool; 3],
}
impl Integration {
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
    pub fn reference_start(&self) -> bool {
        self.timing.legacy_start
    }
    pub fn reference_end(&self) -> bool {
        self.timing.legacy_tick
    }
    pub fn begin_support(&mut self, dynamics: &mut super::movement::Mad) {
        if self.reference_start() {
            self.state.support = [dynamics.mtouch, dynamics.wtouch, dynamics.gtouch];
        } else {
            [dynamics.mtouch, dynamics.wtouch, dynamics.gtouch] = self.state.support;
        }
    }
    pub fn angle(&mut self, role: AngularRate, value: f32) -> i32 {
        self.state.angle(role as usize, value, self.timing.scale)
    }
    pub fn coordinate(&mut self, axis: Coordinate, value: f32) -> i32 {
        self.state
            .coordinate(axis as usize, value, self.timing.scale)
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
        if self.reference_end() {
            self.state.wheels = [[0.0; 4]; 3];
            return;
        }
        // Preserve partial contact until chassis alignment, rather than rebuilding
        // rigid wheels and erasing constraint displacement at each short step.
        let mut x = std::array::from_fn(|k| (body.geometry.keyx[k] + body.x) as f32);
        let mut y = [(ground_offset + body.y) as f32; 4];
        let mut z = std::array::from_fn(|k| (body.geometry.keyz[k] + body.z) as f32);
        super::movement::rot(&mut x, &mut y, body.x, body.y, dynamics.pxy);
        super::movement::rot(&mut y, &mut z, body.y, body.z, dynamics.pzy);
        super::movement::rot(&mut x, &mut z, body.x, body.z, body.xz);
        self.state.wheels = [
            std::array::from_fn(|k| wheels[0][k] - x[k]),
            std::array::from_fn(|k| wheels[1][k] - y[k]),
            std::array::from_fn(|k| wheels[2][k] - z[k]),
        ];
    }
    pub fn record_wall_contact(&mut self, contact: bool) {
        self.state.wall_contact |= contact;
    }
}
