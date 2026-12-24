//! Deterministic AI: stable perception -> ordered goals -> ordered control policies.
//!
//! Java's [Control.preform] is a behavioral reference, not a port. Behaviors own
//! independent rollback memory and exchange typed intents rather than mutating physics.
//! Profiles compose/reorder tactical behaviors around shared navigation and power. To add a
//! capability, add a module, typed config/state variant, dispatch, and canonical encoding.
//!
//! [Control.preform]: https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Control.java#L291
#![allow(
    clippy::needless_pass_by_value,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss
)]
mod ambush;
mod approach;
mod checkpoint;
mod combat;
pub mod config;
#[cfg(test)]
mod corner_tests;
mod diagnostics;
mod driving;
mod execution;
pub use execution::PlannedFlight;
mod lookahead;
#[cfg(test)]
pub(crate) use lookahead::trace as steering_trace;
pub(crate) mod clock;
mod motion;
mod navigation;
#[cfg(test)]
mod obstacle_tests;
mod parallel;
pub use clock::PlanningClock;
pub mod perception;
mod planning;
mod power;
mod prediction;
#[cfg(test)]
mod tactics_tests;
mod targeting;
pub use perception::Observation;
use perception::{Contact, TrackIndex};
mod recovery;
mod repair;
#[cfg(test)]
mod resource_tests;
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
    Power(usize),
    Repair(usize),
    Combat(PlayerId),
    Ambush(PlayerId),
}
impl GoalKind {
    fn digest(self, d: &mut crate::digest::Digest) {
        match self {
            Self::Race => d.byte(0),
            Self::Repair(id) => {
                d.byte(1);
                d.u64(id as u64);
            }
            Self::Combat(id) => {
                d.byte(2);
                d.byte(id.0);
            }
            Self::Ambush(id) => {
                d.byte(3);
                d.byte(id.0);
            }
            Self::Power(id) => {
                d.byte(4);
                d.u64(id as u64);
            }
        }
    }
}
/// Goal selection specifies intent; it never directly changes a car or its input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DriveGoal {
    /// Incoming path endpoint, distinct from a moving steering/lookahead target.
    pub approach: Option<[i32; 3]>,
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
impl DriveGoal {
    fn digest(self, d: &mut crate::digest::Digest) {
        self.kind.digest(d);
        for point in [self.approach, Some(self.target), self.next] {
            d.flag(point.is_some());
            if let Some(point) = point {
                for value in point {
                    d.i32(value);
                }
            }
        }
        d.flag(self.speed_limit.is_some());
        if let Some(speed) = self.speed_limit {
            d.u32(u32::from(speed));
        }
    }
}
/// An objective survives while a prerequisite temporarily owns movement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskPlan {
    pub objective: GoalKind,
    pub movement: DriveGoal,
    /// Resource requested by this task, independent of the driver's opportunistic threshold.
    pub power_target: Option<u8>,
}
impl TaskPlan {
    fn digest(self, d: &mut crate::digest::Digest) {
        self.objective.digest(d);
        self.movement.digest(d);
        d.flag(self.power_target.is_some());
        if let Some(power) = self.power_target {
            d.byte(power);
        }
    }
}
#[derive(Component, Default)]
pub(crate) struct Decision(pub Option<TaskPlan>);
#[derive(Component, Default)]
pub(crate) struct ControlIntent(Input);
#[derive(Resource, Default)]
pub struct Perception(Vec<Observation>);
impl Perception {
    /// Observations sampled at the start of the most recent AI tick, sorted by player ID.
    #[must_use]
    pub fn cars(&self) -> &[Observation] {
        &self.0
    }
}
#[derive(Clone, Copy)]
pub struct Context<'a> {
    /// Physics ticks between frozen planning input and application; zero in live control.
    planning_lead: u32,
    prediction: Option<crate::forecast::MotionSource<'a>>,
    progress: &'a Progress,
    track: &'a Track,
    cars: &'a [Observation],
    me: &'a Observation,
    hz: u32,
    index: &'a TrackIndex,
    race: &'a crate::rules::RaceState,
}
impl Context<'_> {
    /// Fork this tick's current vehicle state without changing the race.
    #[must_use]
    #[tracing::instrument(target = "nfm_sim::ai::search", name = "motion_forecast", skip_all)]
    pub fn forecast(&self) -> Option<crate::forecast::MotionForecast<'_>> {
        self.prediction
            .map(|source| source.capture(self.track, self.me.handling))
    }

    #[must_use]
    pub fn me(&self) -> &Observation {
        self.me
    }
    #[must_use]
    pub fn cars(&self) -> &[Observation] {
        self.cars
    }
    #[must_use]
    pub fn track(&self) -> &Track {
        self.track
    }
    #[must_use]
    pub fn progress(&self) -> &Progress {
        self.progress
    }
    #[must_use]
    pub fn tick_hz(&self) -> u32 {
        self.hz
    }
    #[must_use]
    pub fn geometry(&self) -> perception::TrackView<'_> {
        perception::TrackView {
            track: self.track,
            index: self.index,
        }
    }
    #[must_use]
    pub fn standings(&self) -> &[PlayerId] {
        &self.race.standings
    }
    #[must_use]
    pub fn outcome(&self) -> crate::rules::Outcome {
        self.race.outcome
    }
    #[must_use]
    pub fn laps_remaining(&self) -> u8 {
        self.track.laps.saturating_sub(self.progress.completed_laps)
    }
    /// Signed along-route gap (positive means ahead). Never substitutes Euclidean proximity.
    #[must_use]
    pub fn route_gap(&self, player: PlayerId) -> Option<f32> {
        let other = self.cars.iter().find(|car| car.id == player)?;
        Some(other.route?.distance - self.me.route?.distance)
    }
    fn active(&self) -> bool {
        self.me.active
    }
    fn grounded(&self) -> bool {
        self.me.contact.supported()
    }
    /// Keep driving across a brief contact gap at a ramp seam. Beginning a
    /// trick while the chassis is still within one wheel offset of support
    /// would cancel it into Recovery on the next contact. This affects AI
    /// decisions only; solver contacts and input permissions remain unchanged.
    fn can_drive(&self) -> bool {
        self.grounded()
            || (self.me.aerial_control == crate::air_control::AerialControl::Ready
                && self
                    .geometry()
                    .surface_below(self.me.position)
                    .is_some_and(|surface| {
                        self.me.position[1] - surface.position[1] <= 2.0 * self.me.wheel_offset
                    }))
    }
}
/// Public ordering points for the AI stages within the deterministic tick.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AiSystems {
    Sense,
    Think,
    Control,
    Act,
}

#[derive(bevy_ecs::query::QueryData)]
pub(crate) struct SensedCar {
    id: &'static PlayerId,
    body: &'static VehicleBody,
    physics: &'static VehiclePhysics,
    integration: &'static IntegrationState,
    progress: &'static Progress,
    bot: Has<Brain>,
}
#[tracing::instrument(target = "nfm_sim::tick", name = "ai_sense", skip_all, level = "trace")]
pub(crate) fn sense(
    track: Res<Track>,
    roster: Res<CarRoster>,
    mut view: ResMut<Perception>,
    mut index: ResMut<TrackIndex>,
    mut runtime: ResMut<clock::Runtime>,
    cars: Query<SensedCar>,
) {
    if track.is_changed() {
        *index = TrackIndex::new(&track);
        runtime.environment = Some(Arc::new(clock::Environment {
            track: Arc::new(track.clone()),
            index: index.clone(),
        }));
    }
    view.0.clear();
    for SensedCarItem {
        id,
        body,
        physics,
        integration,
        progress,
        bot,
    } in &cars
    {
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
            human: !bot,
            position: pose.position,
            velocity: crate::world::velocity(physics.motion_velocity()),
            pose,
            contact: Contact {
                wheel_support: physics.wtouch,
                settling_support: physics.mtouch,
                capsized: physics.capsized,
                wall: integration.wall_contact,
                skidding: physics.skid > 0,
            },
            speed: physics.speed,
            steering: body.wxz,
            handling: spec,
            wheel_offset: body.geometry.grat as f32,
            wheelbase: body.geometry.keyz.into_iter().max().unwrap() as f32
                - body.geometry.keyz.into_iter().min().unwrap() as f32,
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
            air_control: [physics.lcomp, physics.rcomp, physics.ucomp, physics.dcomp],
            aerial_control: crate::air_control::AerialControl::for_vehicle(physics, body.y),
            stunt: physics.stunt_progress(),
            route: index.project(progress, pose.position, pose.yaw),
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
#[tracing::instrument(target = "nfm_sim::tick", name = "ai_think", skip_all, level = "trace")]
pub(crate) fn think(
    track: Res<Track>,
    (frequency, index, race): (Res<TickRate>, Res<TrackIndex>, Res<crate::rules::RaceState>),
    (step, random): (
        Res<crate::components::FixedStep>,
        Res<crate::components::SimulationRandom>,
    ),
    view: Res<Perception>,
    mut runtime: ResMut<clock::Runtime>,
    mut cars: Query<ActingCar>,
) {
    for mut car in &mut cars {
        let ctx = Context {
            planning_lead: 0,
            prediction: Some(crate::forecast::MotionSource {
                body: car.body,
                dynamics: car.dynamics,
                integration: car.integration,
                random: &random,
                timing: step.0,
            }),
            progress: car.progress,
            track: &track,
            hz: frequency.0,
            index: &index,
            race: &race,
            cars: &view.0,
            me: &view.0[usize::from(car.id.0)],
        };
        if let Some(update) = runtime.ready.remove(car.id) {
            if let Some(input) = update.immediate {
                runtime.controls.insert(*car.id, input);
            }
            car.state.install_plan(&ctx, &car.brain.0, update);
        }
        car.decision.0 = car.state.fast_plan(&ctx, &car.brain.0);
    }
}
#[derive(bevy_ecs::query::QueryData)]
#[query_data(mutable)]
pub(crate) struct ActingCar {
    id: &'static PlayerId,
    progress: &'static Progress,
    brain: &'static Brain,
    state: &'static mut AiState,
    decision: &'static mut Decision,
    intent: &'static mut ControlIntent,
    body: &'static VehicleBody,
    dynamics: &'static VehiclePhysics,
    integration: &'static IntegrationState,
}
#[tracing::instrument(
    target = "nfm_sim::tick",
    name = "ai_control",
    skip_all,
    level = "trace"
)]
pub(crate) fn control(
    track: Res<Track>,
    (frequency, index, race): (Res<TickRate>, Res<TrackIndex>, Res<crate::rules::RaceState>),
    (step, random): (
        Res<crate::components::FixedStep>,
        Res<crate::components::SimulationRandom>,
    ),
    view: Res<Perception>,
    mut cars: Query<ActingCar>,
    mut runtime: ResMut<clock::Runtime>,
) {
    if cars.is_empty() {
        return;
    }
    for ActingCarItem {
        id,
        progress,
        brain,
        mut state,
        decision,
        mut intent,
        body,
        dynamics,
        integration,
    } in &mut cars
    {
        let ctx = Context {
            planning_lead: 0,
            prediction: Some(crate::forecast::MotionSource {
                body,
                dynamics,
                integration,
                random: &random,
                timing: step.0,
            }),
            progress,
            track: &track,
            hz: frequency.0,
            index: &index,
            race: &race,
            cars: &view.0,
            me: &view.0[usize::from(id.0)],
        };
        intent.0 = runtime
            .controls
            .remove(id)
            .unwrap_or_else(|| state.control_fast(&ctx, &brain.0, decision.0));
    }
}

/// The only AI system that writes player inputs; planners/controllers write intents.
#[tracing::instrument(target = "nfm_sim::tick", name = "ai_act", skip_all, level = "trace")]
pub(crate) fn act(cars: Query<(&PlayerId, &ControlIntent)>, mut controls: ResMut<Controls>) {
    for (id, intent) in &cars {
        controls.0[usize::from(id.0)] = intent.0;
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

/// Candidate searches are ordered: keep the first occurrence so removing an
/// identical rollout cannot change ties or configured maneuver preference.
fn distinct<T: PartialEq>(candidates: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut unique = Vec::new();
    for candidate in candidates {
        if !unique.contains(&candidate) {
            unique.push(candidate);
        }
    }
    unique
}
