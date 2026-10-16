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
    race::{CarRoster, Controls, PlayerId, Progress, TickRate, Track},
    world::WorldPose,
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
    pose: WorldPose,
    grounded: bool,
    speed: f32,
    power: f32,
    attitude: [i32; 2],
    angular_rate: [f32; 2],
    clearance: f64,
    active: bool,
    damage: u8,
    progress: usize,
}
#[derive(Resource, Default)]
pub(crate) struct Perception(Vec<Observation>);
struct Context<'a> {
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
        self.me.grounded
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
        let pose = body.world_pose();
        view.0.push(Observation {
            id: *id,
            position: pose.position,
            velocity: crate::world::velocity(physics.wheel_velocity_sum().map(|v| v / 4.0)),
            pose,
            grounded: physics.mtouch || physics.wtouch,
            speed: physics.speed,
            power: physics.power,
            attitude: [-physics.pxy, physics.pzy],
            angular_rate: [physics.lcomp - physics.rcomp, physics.dcomp - physics.ucomp],
            clearance: clearance(body, &track),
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
    mut cars: Query<(&PlayerId, &Progress, &Brain, &mut AiState, &mut Decision)>,
) {
    for (id, progress, brain, mut state, mut decision) in &mut cars {
        let ctx = Context {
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
    mut cars: Query<(&PlayerId, &Progress, &Brain, &mut AiState, &Decision)>,
) {
    for (id, progress, brain, mut state, decision) in &mut cars {
        let ctx = Context {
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
fn distance(position: [i32; 3], target: [i32; 2]) -> f64 {
    libm::sqrt(distance_squared([position[0], position[2]], target))
}
fn distance_squared(a: [i32; 2], b: [i32; 2]) -> f64 {
    let dx = f64::from(a[0]) - f64::from(b[0]);
    let dz = f64::from(a[1]) - f64::from(b[1]);
    dx * dx + dz * dz
}
#[allow(clippy::cast_possible_truncation)] // atan2 is bounded to +/- pi.
fn heading_error(pose: WorldPose, target: [i32; 2]) -> i32 {
    let dx = f64::from(target[0]) - f64::from(pose.position[0]);
    let dz = f64::from(target[1]) - f64::from(pose.position[2]);
    let desired = (libm::atan2(-dx, -dz) / (std::f64::consts::PI / 180.0)) as i32;
    (desired - pose.yaw.rem_euclid(360) + 180).rem_euclid(360) - 180
}
fn input(bits: u8) -> Input {
    Input::from_bits(bits).expect("known controls")
}

fn clearance(body: &crate::legacy_physics::Body, track: &Track) -> f64 {
    let mut surface = 250_i64;
    for tracker in &track.trackers {
        if tracker.xy == 0
            && tracker.zy == 0
            && (i64::from(body.x) - i64::from(tracker.x)).abs() < i64::from(tracker.radx)
            && (i64::from(body.z) - i64::from(tracker.z)).abs() < i64::from(tracker.radz)
        {
            let top = i64::from(tracker.y) - i64::from(tracker.rady);
            if top >= i64::from(body.y) {
                surface = surface.min(top);
            }
        }
    }
    #[allow(clippy::cast_precision_loss)]
    let height = (surface - i64::from(body.geometry.grat) - i64::from(body.y)) as f64;
    height
}
