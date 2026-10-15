//! Fixed-step conversion at the Java boundary. Velocities retain legacy units.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::float_cmp
)]
use bevy_ecs::prelude::{Component, Resource};

#[derive(Resource, Clone, Copy)]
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
#[derive(Component, Clone, Debug, Default, PartialEq)]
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
