//! Deterministic AI: stable perception -> ordered goals -> ordered control policies.
//!
//! Java's [Control.preform] is a behavioral reference, not a port. Behaviors own
//! independent rollback memory and exchange typed intents rather than mutating physics.
//! Profiles compose/reorder/repeat behaviors without copying the driver. To add a
//! capability, add a module, typed config/state variant, dispatch, and canonical encoding.
//!
//! [Control.preform]: https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Control.java#L291
#![allow(
    clippy::needless_pass_by_value,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss
)]
mod combat;
pub mod config;
mod driving;
mod navigation;
mod planning;
mod recovery;
mod repair;
#[cfg(all(test, feature = "legacy-oracle"))]
mod scenario_tests;
mod state;
#[cfg(test)]
mod stunt_tests;
mod stunts;
#[cfg(all(test, feature = "legacy-oracle"))]
mod tests;
use crate::{
    components::{IntegrationState, VehicleBody, VehiclePhysics},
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
    /// Preview for braking, never permission to skip the required target.
    pub next: Option<[i32; 3]>,
    pub speed_limit: Option<u16>,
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
    position: [f32; 3],
    velocity: [f32; 3],
    pose: WorldPose,
    grounded: bool,
    speed: f32,
    max_speed: f32,
    braking: f32,
    radius: f32,
    power: f32,
    power_reserve_seconds: f32,
    attitude: [f32; 2],
    angular_rate: [f32; 2],
    clearance: f64,
    active: bool,
    damage: u8,
    progress: usize,
    checkpoint_distance: f64,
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
    cars: Query<(
        &PlayerId,
        &VehicleBody,
        &VehiclePhysics,
        &IntegrationState,
        &Progress,
    )>,
) {
    view.0.clear();
    for (id, body, physics, integration, progress) in &cars {
        let spec = roster.0[usize::from(id.0)].spec();
        let mut pose = body.world_pose();
        // Mad.drive reports pitch inversion to Control.preform as zyinv.
        // After a somersault the equivalent upright pose can have pitch and
        // roll at 180 degrees: its ground heading is opposite the raw yaw.
        // https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Control.java#L1861
        let pitch = (physics.pzy + 180.0).rem_euclid(360.0) - 180.0;
        if pitch.abs() > 90.0 {
            pose.yaw += 180.0;
        }
        view.0.push(Observation {
            id: *id,
            position: pose.position,
            velocity: crate::world::velocity(physics.wheel_velocity_sum().map(|v| v / 4.0)),
            pose,
            grounded: physics.mtouch || physics.wtouch,
            speed: physics.speed,
            max_speed: spec.swits[2] as f32,
            braking: (spec.handb / 2) as f32,
            radius: body
                .geometry
                .keyx
                .iter()
                .map(|x| x.abs())
                .max()
                .unwrap_or(100) as f32,
            power: physics.power,
            power_reserve_seconds: (physics.xtpower as f32 - integration.power_boost_remainder)
                .max(0.0)
                / crate::race::LEGACY_UPDATES_PER_SECOND,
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
            checkpoint_distance: track.next_checkpoint(progress).map_or(0.0, |gate| {
                let point = crate::world::position([gate.x, gate.y, gate.z]);
                distance(pose.position, [point[0] as f32, point[2] as f32])
            }),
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
fn distance(position: [f32; 3], target: [f32; 2]) -> f64 {
    libm::sqrt(distance_squared([position[0], position[2]], target))
}
fn distance_squared(a: [f32; 2], b: [f32; 2]) -> f64 {
    let dx = f64::from(a[0]) - f64::from(b[0]);
    let dz = f64::from(a[1]) - f64::from(b[1]);
    dx * dx + dz * dz
}
#[allow(clippy::cast_possible_truncation)] // atan2 is bounded to +/- pi.
fn heading_error(pose: WorldPose, target: [i32; 2]) -> i32 {
    let dx = f64::from(target[0]) - f64::from(pose.position[0]);
    let dz = f64::from(target[1]) - f64::from(pose.position[2]);
    let desired = (libm::atan2(-dx, -dz) / (std::f64::consts::PI / 180.0)) as i32;
    (desired - pose.yaw.rem_euclid(360.0) as i32 + 180).rem_euclid(360) - 180
}
fn input(bits: u8) -> Input {
    Input::from_bits(bits).expect("known controls")
}

fn clearance(body: &crate::legacy_physics::Body, track: &Track) -> f64 {
    let mut surface = 250.0_f32;
    for tracker in &track.trackers {
        if tracker.xy == 0
            && tracker.zy == 0
            && (body.x - tracker.x as f32).abs() < tracker.radx as f32
            && (body.z - tracker.z as f32).abs() < tracker.radz as f32
        {
            let top = (tracker.y - tracker.rady) as f32;
            if top >= body.y {
                surface = surface.min(top);
            }
        }
    }
    #[allow(clippy::cast_precision_loss)]
    f64::from(surface - body.geometry.grat as f32 - body.y)
}
