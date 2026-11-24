//! Tick-local, read-only observations. Derived queries are rebuilt from authoritative state.
mod flight;
mod route;
mod terrain;
use crate::{
    input::Input,
    legacy_physics::{CarSpec, VehicleDynamics},
    race::{LEGACY_UPDATES_PER_SECOND, Progress, Track},
    world::WorldPose,
};
use bevy_ecs::prelude::*;
pub use flight::FlightApproach;
pub(super) use flight::{Trajectory, translation};
pub use route::{RoadAhead, RoutePosition};
pub use terrain::{
    GroundRoute, Landing, Launch, NavigationMap, RampFeature, RampJump, RouteError, SupportPatch,
    Surface, SurfaceConnection, SurfaceKind, WallHit,
};

pub(in crate::ai) use terrain::grip_scale;

// These independent solver facts can coexist; an exclusive enum would lose information.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Contact {
    pub wheel_support: bool,
    /// Solver's settling/traction latch; not an instantaneous wheel count.
    pub settling_support: bool,
    pub capsized: bool,
    /// Wall contact from the most recently completed solver pass.
    pub wall: bool,
    pub skidding: bool,
}
impl Contact {
    #[must_use]
    pub const fn supported(self) -> bool {
        self.wheel_support || self.settling_support
    }
}
/// Positions are canonical centimetres, velocities centimetres per authored update,
/// and angular rates degrees per authored update. No render interpolation is observed.
#[derive(Clone, Debug)]
pub struct Observation {
    pub id: crate::race::PlayerId,
    /// Human-controlled roster slot (local or remote), derived from ECS ownership.
    pub human: bool,
    pub position: [f32; 3],
    /// Passive velocity; flight prediction composes commanded trick translation.
    pub velocity: [f32; 3],
    pub pose: WorldPose,
    pub contact: Contact,
    pub speed: f32,
    /// Current wheel-steering actuator angle in authored degrees.
    pub steering: f32,
    /// Immutable car-specific coefficients, rather than duplicated derived limits.
    pub handling: CarSpec,
    pub radius: f32,
    pub wheel_offset: f32,
    /// Front-to-rear axle span from authored wheel geometry, in centimetres.
    pub wheelbase: f32,
    pub power: f32,
    pub power_reserve_seconds: f32,
    pub attitude: [f32; 2],
    /// Independent actuator channels; equal rates can hide opposing stored input.
    pub air_control: [f32; 4],
    pub aerial_control: crate::air_control::AerialControl,
    /// Current flight bookkeeping and the unbanked award if landed.
    pub stunt: crate::legacy_physics::StuntProgress,
    pub active: bool,
    pub damage: u8,
    /// Required checkpoints cleared, including completed laps; not a route estimate.
    pub progress: usize,
    /// Horizontal centimetres to the next required checkpoint.
    pub checkpoint_distance: f64,
    /// Checkpoint-bounded course projection, including completed laps.
    pub route: Option<RoutePosition>,
}
impl Observation {
    /// Refresh motion-dependent facts from a private rollout. Identity/handling
    /// and race/progress facts are unchanged; route is recomputed by the caller.
    pub(crate) fn with_motion(&self, forecast: &crate::forecast::MotionForecast<'_>) -> Self {
        let physics = forecast.dynamics();
        let mut pose = forecast.body().world_pose();
        let pitch = (physics.pzy + 180.0).rem_euclid(360.0) - 180.0;
        if pitch.abs() > 90.0 {
            pose.yaw += 180.0;
        }
        Self {
            position: forecast.position(),
            velocity: crate::world::velocity(physics.motion_velocity()),
            pose,
            contact: Contact {
                wheel_support: physics.wtouch,
                settling_support: physics.mtouch,
                capsized: physics.capsized,
                wall: forecast.wall_contact(),
                skidding: physics.skid > 0,
            },
            speed: physics.speed,
            steering: forecast.body().wxz,
            power: physics.power,
            power_reserve_seconds: (physics.xtpower as f32
                - forecast.integration().power_boost_remainder)
                .max(0.0)
                / LEGACY_UPDATES_PER_SECOND,
            attitude: [-physics.pxy, physics.pzy],
            air_control: [physics.lcomp, physics.rcomp, physics.ucomp, physics.dcomp],
            aerial_control: crate::air_control::AerialControl::for_vehicle(
                physics,
                forecast.body().y,
            ),
            stunt: physics.stunt_progress(),
            active: self.active && !physics.is_destroyed(),
            damage: u8::try_from(
                (i64::from(physics.hitmag) * 100 / i64::from(self.handling.maxmag)).clamp(0, 100),
            )
            .expect("clamped damage"),
            route: None,
            ..self.clone()
        }
    }

    #[must_use]
    pub fn angular_rate(&self) -> [f32; 2] {
        [
            self.air_control[0] - self.air_control[1],
            self.air_control[3] - self.air_control[2],
        ]
    }

    /// Predict a point interception during a bounded trick-input hold, then
    /// neutral flight. Assumes fixed attitude and excludes future contacts.
    #[must_use]
    pub fn flight_approach(
        &self,
        target: [f32; 3],
        input: Input,
        hold_seconds: f32,
        horizon_seconds: f32,
    ) -> Option<FlightApproach> {
        flight::approach(self, target, input, hold_seconds, horizon_seconds)
    }
    pub(in crate::ai) fn repair_approach(
        &self,
        station: &crate::stage::RepairStation,
        input: Input,
        hold: f32,
        horizon: f32,
    ) -> Option<FlightApproach> {
        flight::repair_approach(self, station, input, hold, horizon)
    }
    #[must_use]
    pub fn max_speed(&self) -> f32 {
        self.handling.swits[2] as f32
    }
    /// Terminal full-throttle speed at current power, using the production rule.
    #[must_use]
    pub fn powered_speed(&self) -> f32 {
        let mut dynamics = VehicleDynamics {
            speed: self.max_speed() + 1.0,
            power: self.power,
            ..Default::default()
        };
        dynamics.accelerate(super::input(Input::UP), self.handling);
        dynamics.speed
    }
    #[must_use]
    pub fn braking(&self) -> f32 {
        (self.handling.handb / 2) as f32
    }
    /// Exact ground-throttle rule for current power/speed, before traction and contacts.
    /// Returns the scalar speed change per source update, not a promised acceleration.
    #[must_use]
    pub fn ground_speed_change(&self, input: Input) -> f32 {
        let mut dynamics = VehicleDynamics {
            speed: self.speed,
            power: self.power,
            ..Default::default()
        };
        dynamics.accelerate(input, self.handling);
        dynamics.speed - self.speed
    }
}
#[derive(Resource, Default, Clone)]
pub struct TrackIndex {
    route: std::sync::Arc<route::RouteMap>,
    terrain: std::sync::Arc<terrain::TerrainIndex>,
}
impl TrackIndex {
    #[must_use]
    pub fn new(track: &Track) -> Self {
        Self {
            route: std::sync::Arc::new(route::RouteMap::new(track)),
            terrain: std::sync::Arc::new(terrain::TerrainIndex::new(track)),
        }
    }
    /// Borrow queries for the track used to build this index. Rebuild after changing tracks.
    #[must_use]
    pub fn view<'a>(&'a self, track: &'a Track) -> TrackView<'a> {
        TrackView { track, index: self }
    }
    pub(crate) fn project(
        &self,
        progress: &Progress,
        position: [f32; 3],
        yaw: f32,
    ) -> Option<RoutePosition> {
        self.route.project(position, yaw, progress)
    }
}
/// Tick-local wall broad phase shared by the planar steering alternatives.
pub(in crate::ai) struct GroundSweep<'a> {
    walls: Vec<SweepWall<'a>>,
    view: Option<TrackView<'a>>,
}
struct SweepWall<'a> {
    index: usize,
    tracker: &'a crate::legacy_physics::Tracker,
    min: [f64; 3],
    max: [f64; 3],
}
impl<'a> SweepWall<'a> {
    fn new(index: usize, tracker: &'a crate::legacy_physics::Tracker) -> Self {
        let center = crate::world::position([tracker.x, tracker.y, tracker.z]).map(f64::from);
        let extent = [tracker.radx, tracker.rady, tracker.radz].map(f64::from);
        Self {
            index,
            tracker,
            min: std::array::from_fn(|axis| center[axis] - extent[axis]),
            max: std::array::from_fn(|axis| center[axis] + extent[axis]),
        }
    }
}
impl GroundSweep<'_> {
    fn hidden_seam(&self, wall: usize, point: [f32; 3]) -> bool {
        self.view
            .is_some_and(|view| view.navigation().seam_hides_wall(view.track, wall, point))
    }
    pub fn wall_count(&self) -> usize {
        self.walls.len()
    }
    /// The planar model needs obstruction of the complete wheel step, not a
    /// nearest hit per wheel. Cull the shared wheel envelope once per wall,
    /// then retain the same finite, directed narrow phase for each local ray.
    pub fn blocked(&self, from: [[f32; 3]; 4], to: [[f32; 3]; 4], margin: f32) -> bool {
        let finite = from.into_iter().chain(to).flatten().all(f32::is_finite)
            && margin.is_finite()
            && margin >= 0.0;
        if !finite {
            return from.into_iter().zip(to).any(|(a, b)| {
                terrain::wall_clearance_filtered(
                    self.walls.iter().map(|wall| (wall.index, wall.tracker)),
                    a,
                    b,
                    margin,
                    |wall, point| self.hidden_seam(wall, point),
                )
                .is_some()
            });
        }
        // Closed f64 bounds retain contacts at authored faces and cell edges.
        let bounds: [([f64; 3], [f64; 3]); 4] = std::array::from_fn(|ray| {
            (
                std::array::from_fn(|axis| {
                    f64::from(from[ray][axis]).min(f64::from(to[ray][axis])) - f64::from(margin)
                }),
                std::array::from_fn(|axis| {
                    f64::from(from[ray][axis]).max(f64::from(to[ray][axis])) + f64::from(margin)
                }),
            )
        });
        let min = std::array::from_fn::<_, 3, _>(|axis| {
            bounds
                .iter()
                .map(|b| b.0[axis])
                .fold(f64::INFINITY, f64::min)
        });
        let max = std::array::from_fn::<_, 3, _>(|axis| {
            bounds
                .iter()
                .map(|b| b.1[axis])
                .fold(f64::NEG_INFINITY, f64::max)
        });
        let overlaps = |wall: &SweepWall<'_>, min: [f64; 3], max: [f64; 3]| {
            (0..3).all(|axis| !(max[axis] < wall.min[axis] || min[axis] > wall.max[axis]))
        };
        self.walls.iter().any(|wall| {
            overlaps(wall, min, max)
                && bounds.iter().enumerate().any(|(ray, &(min, max))| {
                    overlaps(wall, min, max)
                        && terrain::wall_clearance_filtered(
                            std::iter::once((wall.index, wall.tracker)),
                            from[ray],
                            to[ray],
                            margin,
                            |wall, point| self.hidden_seam(wall, point),
                        )
                        .is_some()
                })
        })
    }
}
/// Borrowed geometry and route queries, shared by goals/controllers without mutable solver access.
#[derive(Clone, Copy)]
pub struct TrackView<'a> {
    pub(crate) track: &'a Track,
    pub(crate) index: &'a TrackIndex,
}
impl<'a> TrackView<'a> {
    /// Broad-phase applicability check: a flat model cannot qualify a path crossing an incline.
    pub(in crate::ai) fn incline_between(self, from: [f32; 3], to: [f32; 3], margin: f32) -> bool {
        self.navigation()
            .ramps()
            .iter()
            .flat_map(|r| &r.trackers)
            .any(|&i| {
                let t = &self.track.trackers[i];
                let x = t.x as f32;
                let z = -t.z as f32;
                x + t.radx as f32 + margin >= from[0].min(to[0])
                    && x - t.radx as f32 - margin <= from[0].max(to[0])
                    && z + t.radz as f32 + margin >= from[2].min(to[2])
                    && z - t.radz as f32 - margin <= from[2].max(to[2])
            })
    }
    pub(in crate::ai) fn ground_sweep(
        self,
        position: [f32; 3],
        range: f32,
        margin: f32,
    ) -> GroundSweep<'a> {
        GroundSweep {
            view: Some(self),
            walls: self
                .navigation()
                .nearby_walls(self.track, position, range, margin)
                .map(|(index, tracker)| SweepWall::new(index, tracker))
                .collect(),
        }
    }
    /// Incoming horizontal direction at the required gate from the authored
    /// route; unknown for checkpoint-only fallback guidance.
    #[must_use]
    pub fn checkpoint_approach(self, progress: &Progress) -> Option<[f32; 3]> {
        self.index.route.checkpoint_approach(progress)
    }
    #[must_use]
    pub fn navigation(self) -> &'a NavigationMap {
        &self.index.terrain.navigation
    }

    #[must_use]
    pub fn project(
        self,
        position: [f32; 3],
        yaw: f32,
        progress: &Progress,
    ) -> Option<RoutePosition> {
        self.index.route.project(position, yaw, progress)
    }
    /// Required gate distance through the actual finish, including remaining laps.
    #[must_use]
    pub fn remaining_race_distance(self, progress: &Progress, route: RoutePosition) -> Option<f32> {
        self.index.route.remaining(progress, route, self.track.laps)
    }
    /// Lookahead stops at the required checkpoint. Marker metadata is advisory only.
    #[must_use]
    pub fn ahead(self, route: RoutePosition, distance: f32) -> Option<RoadAhead> {
        self.index.route.ahead(route, distance)
    }
    /// Actual arcade tyre material at the body position. This ordered source
    /// query differs from finding the highest supporting surface below a car.
    #[must_use]
    pub fn grip_scale(self, position: [f32; 3]) -> f32 {
        self.index.terrain.grip_at(self.track, position)
    }

    pub(in crate::ai) fn material_window(
        self,
        position: [f32; 3],
        range: f32,
    ) -> Vec<crate::legacy_physics::Tracker> {
        self.index
            .terrain
            .material_window(self.track, position, range)
    }

    #[must_use]
    pub fn surface_below(self, position: [f32; 3]) -> Option<Surface> {
        self.index.terrain.below(self.track, position)
    }
    #[must_use]
    pub fn clearance(self, car: &Observation) -> Option<f32> {
        let foot = [
            car.position[0],
            car.position[1] - car.wheel_offset,
            car.position[2],
        ];
        self.surface_below([foot[0], foot[1], foot[2]])
            .map(|s| (foot[1] - s.position[1]).max(0.0))
    }
    /// Nearby ordinary ramps with an alignment point, natural launch and landing estimate.
    /// Searches are for goal changes, not a mandatory scan in every controller tick.
    #[must_use]
    pub fn launches(self, car: &Observation, range: f32, alignment: [f32; 3]) -> Vec<Launch> {
        self.index
            .terrain
            .launches(self.track, car, range, alignment)
    }
    /// Geometric flight opportunities with valid run-up targets. No ground
    /// path is searched until a goal chooses one and driving resolves its route.
    pub(in crate::ai) fn launch_candidates(
        self,
        car: &Observation,
        range: f32,
        alignment: [f32; 3],
    ) -> Vec<Launch> {
        self.index
            .terrain
            .launch_candidates(self.track, car, range, alignment)
    }
    /// Nearby power opportunities with a visible approach; avoids planning
    /// separate detours before the driving layer has selected its goal.
    pub(in crate::ai) fn visible_launches(
        self,
        car: &Observation,
        range: f32,
        alignment: [f32; 3],
    ) -> Vec<Launch> {
        self.index
            .terrain
            .visible_launches(self.track, car, range, alignment)
    }
    pub(in crate::ai) fn angled_launch(
        self,
        car: &Observation,
        launch: &Launch,
        line: [f32; 3],
        direction: [f32; 2],
    ) -> Option<Launch> {
        self.index
            .terrain
            .angled_launch(self.track, car, launch, line, direction)
    }

    /// Swept segment clearance against finite walls, including changing height;
    /// distance is horizontal. Ramps remain support surfaces.
    #[must_use]
    pub fn wall_clearance(self, origin: [f32; 3], end: [f32; 3], radius: f32) -> Option<WallHit> {
        self.index
            .terrain
            .navigation
            .clearance(self.track, origin, end, radius)
    }
    pub(in crate::ai) fn wall_overlap(self, position: [f32; 3], radius: f32) -> bool {
        self.index
            .terrain
            .navigation
            .overlaps(self.track, position, radius)
    }
    /// Complete geometric route through nearby obstacles, including direct paths.
    /// A budget failure is distinct from unreachable geometry. Motion feasibility,
    /// supporting height along an edge and other vehicles require separate checks.
    /// # Errors
    /// Rejects invalid coordinates/clearance, exhausted search budgets and
    /// unreachable explored geometry as distinct cases.
    pub fn ground_route(
        self,
        origin: [f32; 3],
        end: [f32; 3],
        margin: f32,
    ) -> Result<GroundRoute, RouteError> {
        terrain::ground_route(
            &self.index.terrain.navigation,
            self.track,
            origin,
            end,
            margin,
        )
    }
    /// Find a geometric route to any point in a convex horizontal region.
    /// One/two vertices represent a point/segment; winding can be clockwise or counter-clockwise.
    /// # Errors
    /// Rejects invalid/non-convex regions, exhausted budgets and unreachable explored geometry.
    pub fn ground_route_in(
        self,
        origin: [f32; 3],
        region: &[[f32; 3]],
        margin: f32,
    ) -> Result<GroundRoute, RouteError> {
        terrain::ground_route_in(
            &self.index.terrain.navigation,
            self.track,
            origin,
            region,
            margin,
        )
    }
    /// Check the entire fixed-pose ballistic arc against finite wall volumes,
    /// including input release and the apex. Unknown/invalid horizons are unsafe.
    #[must_use]
    pub fn flight_is_clear(
        self,
        car: &Observation,
        input: Input,
        hold_seconds: f32,
        horizon_seconds: f32,
        margin: f32,
    ) -> bool {
        hold_seconds.is_finite()
            && horizon_seconds.is_finite()
            && margin.is_finite()
            && (0.0..=8.0).contains(&hold_seconds)
            && horizon_seconds > 0.0
            && horizon_seconds <= 8.0
            && car
                .position
                .iter()
                .chain(&car.velocity)
                .all(|v| v.is_finite())
            && margin >= 0.0
            && flight::Trajectory::new(
                car.position,
                car.velocity,
                flight::translation(car, input),
                hold_seconds,
            )
            .is_clear(self.track, horizon_seconds, margin)
    }
    /// A rising ramp on this approach whose same-speed ballistic launch clears
    /// the blocking wall and reaches a supported landing beyond it. An estimate,
    /// not permission to jump from flat ground or skip required checkpoints.
    #[must_use]
    pub fn ramp_jump(
        self,
        car: &Observation,
        target: [f32; 3],
        wall: WallHit,
        margin: f32,
    ) -> Option<RampJump> {
        self.index
            .terrain
            .ramp_jump(self.track, car, target, wall, margin)
    }
    /// Ballistic forecast with current horizontal velocity, no future inputs or car collisions.
    #[must_use]
    pub fn landing(self, car: &Observation) -> Option<Landing> {
        self.index
            .terrain
            .landing(self.track, car.position, car.velocity, car.wheel_offset)
    }
    /// Forecast trick translation for a bounded hold, then neutral flight. Assumes
    /// trick mode is active and attitude/heading stay fixed; does not forecast rotation.
    /// Best used for short comparisons near a stable pose, not whole trick sequences.
    #[must_use]
    pub fn landing_with_air_input(
        self,
        car: &Observation,
        input: Input,
        hold_seconds: f32,
    ) -> Option<Landing> {
        if !hold_seconds.is_finite() {
            return None;
        }
        self.index.terrain.with_translation(
            self.track,
            car.position,
            car.velocity,
            car.wheel_offset,
            (
                flight::translation(car, input),
                hold_seconds.clamp(0.0, 8.0),
            ),
        )
    }
    #[must_use]
    pub fn velocity_per_second(velocity: [f32; 3]) -> [f32; 3] {
        velocity.map(|v| v * LEGACY_UPDATES_PER_SECOND)
    }
}

#[cfg(test)]
mod tests;
