//! Deterministic AI: stable perception -> ordered goals -> ordered control policies.
//!
//! Java's [Control.preform] is a behavioral reference, not a port. Behaviors own
//! independent rollback memory and exchange typed intents rather than mutating physics.
//! Profiles compose/reorder/repeat behaviors without copying the driver. To add a
//! capability, add a module, typed config/state variant, dispatch, and canonical encoding.
//!
//! [Control.preform]: https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Control.java#L291
#![allow(clippy::needless_pass_by_value)]
mod combat;
pub mod config;
mod driving;
mod navigation;
mod recovery;
mod repair;
mod state;
mod stunts;
#[cfg(test)]
mod tests;
use crate::{
    components::{VehicleBody, VehiclePhysics},
    input::Input,
    legacy_physics::{Body, VehicleDynamics},
    race::{CarRoster, Controls, PlayerId, Progress, TickRate, Track},
};
use bevy_ecs::prelude::*;
pub use state::AiState;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoalKind {
    Race,
    Repair(usize),
    Combat(PlayerId),
}
/// Goal selection specifies intent; it never directly changes a car or its input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DriveGoal {
    pub target: [i32; 3],
    pub kind: GoalKind,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControllerKind {
    Recovery,
    Stunts,
    Driving,
}
#[derive(Component)]
pub(crate) struct Brain(pub Arc<config::Profile>);
#[derive(Component, Default)]
pub(crate) struct Decision(Option<DriveGoal>);
#[derive(Clone, Debug)]
struct Observation {
    id: PlayerId,
    position: [i32; 3],
    velocity: [f32; 3],
    active: bool,
    damage: u8,
    progress: usize,
}
#[derive(Resource, Default)]
pub(crate) struct Perception(Vec<Observation>);
struct Context<'a> {
    body: &'a Body,
    physics: &'a VehicleDynamics,
    progress: &'a Progress,
    track: &'a Track,
    cars: &'a [Observation],
    me: &'a Observation,
    hz: u32,
}
impl Context<'_> {
    fn active(&self) -> bool {
        self.me.active
    }
    fn grounded(&self) -> bool {
        self.physics.mtouch || self.physics.wtouch
    }
}
/// Public ordering points for the AI stages within the deterministic tick.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AiSystems {
    Sense,
    Think,
    Act,
}

pub(crate) fn sense(
    track: Res<Track>,
    roster: Res<CarRoster>,
    mut view: ResMut<Perception>,
    cars: Query<(&PlayerId, &VehicleBody, &VehiclePhysics, &Progress)>,
) {
    view.0.clear();
    for (id, body, physics, progress) in &cars {
        let spec = roster.0[usize::from(id.0)].spec();
        view.0.push(Observation {
            id: *id,
            position: [body.x, body.y, body.z],
            velocity: physics.wheel_velocity_sum().map(|v| v / 4.0),
            active: progress.finished_at.is_none()
                && progress.eliminated_at.is_none()
                && !physics.is_destroyed(),
            damage: u8::try_from(
                (i64::from(physics.hitmag) * 100 / i64::from(spec.maxmag)).clamp(0, 100),
            )
            .expect("clamped percentage"),
            progress: usize::from(progress.completed_laps) * track.checkpoints.len()
                + progress.next_checkpoint,
        });
    }
    view.0.sort_unstable_by_key(|car| car.id);
}
pub(crate) fn think(
    track: Res<Track>,
    rate: Res<TickRate>,
    view: Res<Perception>,
    mut cars: Query<(
        &PlayerId,
        &VehicleBody,
        &VehiclePhysics,
        &Progress,
        &Brain,
        &mut AiState,
        &mut Decision,
    )>,
) {
    for (id, body, physics, progress, brain, mut state, mut decision) in &mut cars {
        let ctx = Context {
            body,
            physics,
            progress,
            track: &track,
            hz: rate.0,
            cars: &view.0,
            me: &view.0[usize::from(id.0)],
        };
        decision.0 = state.select_goal(&ctx, &brain.0);
    }
}
pub(crate) fn act(
    track: Res<Track>,
    rate: Res<TickRate>,
    view: Res<Perception>,
    mut controls: ResMut<Controls>,
    mut cars: Query<(
        &PlayerId,
        &VehicleBody,
        &VehiclePhysics,
        &Progress,
        &Brain,
        &mut AiState,
        &Decision,
    )>,
) {
    for (id, body, physics, progress, brain, mut state, decision) in &mut cars {
        let ctx = Context {
            body,
            physics,
            progress,
            track: &track,
            hz: rate.0,
            cars: &view.0,
            me: &view.0[usize::from(id.0)],
        };
        controls.0[usize::from(id.0)] = state.control(&ctx, &brain.0, decision.0);
    }
}
fn ticks(ms: u16, hz: u32) -> u32 {
    (u32::from(ms) * hz).div_ceil(1000)
}
fn distance(body: &Body, target: [i32; 2]) -> f64 {
    libm::sqrt(distance_squared([body.x, body.z], target))
}
fn distance_squared(a: [i32; 2], b: [i32; 2]) -> f64 {
    let dx = f64::from(a[0]) - f64::from(b[0]);
    let dz = f64::from(a[1]) - f64::from(b[1]);
    dx * dx + dz * dz
}
#[allow(clippy::cast_possible_truncation)] // atan2 is bounded to +/- pi.
fn heading_error(body: &Body, target: [i32; 2]) -> i32 {
    let dx = f64::from(target[0]) - f64::from(body.x);
    let dz = f64::from(target[1]) - f64::from(body.z);
    let desired = (libm::atan2(-dx, dz) / (std::f64::consts::PI / 180.0)) as i32;
    (desired - body.xz.rem_euclid(360) + 180).rem_euclid(360) - 180
}
fn input(bits: u8) -> Input {
    Input::from_bits(bits).expect("known controls")
}
