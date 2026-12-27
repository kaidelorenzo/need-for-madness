//! Race rules are ECS state, independent from the legacy movement implementation.
// Bevy systems receive their SystemParam values by value.
#![allow(clippy::needless_pass_by_value, clippy::cast_precision_loss)]
use crate::car::CarDefinition;
use crate::components::{
    FixedStep, IntegrationState, SimulationRandom, VehicleBody, VehiclePhysics,
};
use crate::input::Input;
use crate::legacy_physics::PhysicsRandom;
use crate::legacy_physics::{Body, Tracker, VehicleDynamics};
#[cfg(test)]
use crate::legacy_physics::{CarContacts, CarImpact};
pub use crate::rules::{Outcome, RaceState, RepairState, Victory};
use bevy_ecs::prelude::*;
use std::sync::Arc;

use crate::roster::PlayerCount;
/// Default fixed simulation frequency when content does not choose one.
pub const TICK_HZ: u32 = 120;
/// Nominal rate of the original racing loop: 11 updates per 530 milliseconds.
///
/// [`GameSparker.run`](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/GameSparker.java#L1703)
/// adjusted its frame delay toward this measured interval. The modern fixed-step
/// adapter uses the stable target rather than reproducing the wall-clock feedback
/// controller.
pub const LEGACY_UPDATES_PER_SECOND: f32 = 1_100.0 / 53.0;

#[derive(Resource)]
pub(crate) struct TickRate(pub(crate) u32);

#[derive(
    Component,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct PlayerId(pub u8);

#[derive(Component, Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Progress {
    pub next_checkpoint: usize,
    pub completed_laps: u8,
    /// Completed driving ticks in this run, excluding held countdown steps.
    pub elapsed_ticks: u32,
    /// Elapsed driving ticks at the start of the current lap.
    pub lap_started_at: u32,
    pub best_lap_ticks: Option<u32>,
    pub finished_at: Option<u32>,
    pub eliminated_at: Option<u32>,
    /// Recent physical car contact, independent of collision response.
    pub last_collision: Option<CollisionCredit>,
    /// Frozen when eliminated; presentation reads this only from confirmed state.
    pub wasted_by: Option<PlayerId>,
    pub repair: RepairState,
}

/// Java's 70-reference-update attribution window, expressed in simulation time.
/// Mad.lastcolido is refreshed by car contact, not by scenery or landing damage.
/// [Mad.colide](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L2369).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CollisionCredit {
    pub player: PlayerId,
    pub frame: u32,
}
impl CollisionCredit {
    #[must_use]
    pub fn player_at(self, frame: u32, hz: u32) -> Option<PlayerId> {
        let age = u64::from(frame.checked_sub(self.frame)?);
        (age * 1100 <= 70 * 53 * u64::from(hz)).then_some(self.player)
    }
}

#[derive(Clone, Debug)]
pub struct Checkpoint {
    pub x: i32,
    pub z: i32,
    pub axis: Axis,
    pub y: i32,
}
#[derive(Clone, Copy, Debug)]
pub enum Axis {
    X,
    Z,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StageAtmosphere {
    pub lights_on: bool,
    pub sky_flash: bool,
    pub fog: [u8; 3],
    pub clouds: [u8; 3],
    /// Weight toward the sky color in `clouds(r,g,b,blend,height)`, not density.
    pub cloud_sky_blend: u8,
    pub cloud_height: i32,
    pub fade_from: i32,
    pub density: u8,
}
impl Default for StageAtmosphere {
    fn default() -> Self {
        Self {
            lights_on: false,
            sky_flash: false,
            fog: [143, 186, 212],
            clouds: [255; 3],
            cloud_sky_blend: 3,
            cloud_height: -1200,
            fade_from: 6000,
            density: 4,
        }
    }
}

/// Authored stage scenery inputs consumed by disposable presentation systems.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StageScenery {
    pub color_snap: [i16; 3],
    pub texture: [u8; 3],
    pub texture_blend: u8,
    pub mountain_seed: u32,
    /// Source maxl/maxr/maxb/maxt edges in centimetres; absent edges use object bounds.
    pub boundaries: [Option<i32>; 4],
}
impl Default for StageScenery {
    fn default() -> Self {
        Self {
            color_snap: [0; 3],
            texture: [94, 110, 82],
            texture_blend: 0,
            mountain_seed: 0,
            boundaries: [None; 4],
        }
    }
}

/// A waiting position and a checkpoint-bounded approach that an ambusher covers.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct AmbushTrap {
    pub position: [i32; 3],
    pub setup_after: u16,
    pub launch_after: u16,
    pub launch_near: [i32; 2],
    pub launch_radius: u16,
}

impl AmbushTrap {
    #[must_use]
    pub fn valid(&self) -> bool {
        self.setup_after <= self.launch_after && self.launch_radius > 0
    }
}

#[derive(Resource, Clone, Debug)]
pub struct Track {
    pub trackers: Vec<Tracker>,
    pub checkpoints: Vec<Checkpoint>,
    pub laps: u8,
    pub name: String,
    pub objects: Vec<crate::stage::PlacedObject>,
    pub route: Vec<crate::stage::RoutePoint>,
    /// Track-authored tactical locations in canonical centimetres, usable by any car.
    pub ambush_spots: Vec<[i32; 3]>,
    pub ambush_traps: Vec<AmbushTrap>,
    pub repairs: Vec<crate::stage::RepairStation>,
    pub grid: Vec<crate::stage::GridPosition>,
    pub repair_limit: Option<u8>,
    pub sky: [u8; 3],
    pub ground: [u8; 3],
    pub atmosphere: StageAtmosphere,
    pub scenery: StageScenery,
}

impl Track {
    /// Authored surface class under an X/Z point in source coordinates.
    #[must_use]
    pub fn surface_skid(&self, position: [f32; 2]) -> u8 {
        crate::legacy_physics::surface_skid(&self.trackers, position)
    }

    /// Circuit guidance, excluding auxiliary roads after its trailing `po` marker.
    /// Java wraps focus to zero at an off-route marker. Preserve markers before
    /// the final gate (as in stage 26), so this view can never remove a checkpoint.
    /// All authored points remain available in `route` for other navigation.
    /// Reference: <https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1613>.
    #[must_use]
    pub fn racing_route(&self) -> &[crate::stage::RoutePoint] {
        let end = self
            .route
            .iter()
            .rposition(|point| point.kind > 0)
            .and_then(|last_gate| {
                self.route
                    .iter()
                    .enumerate()
                    .skip(last_gate + 1)
                    .find(|(_, point)| point.kind == -3)
                    .map(|(index, _)| index)
            })
            .unwrap_or(self.route.len());
        &self.route[..end]
    }

    /// Required gate, independent of any AI route or local presentation.
    #[must_use]
    pub fn next_checkpoint(&self, progress: &Progress) -> Option<&Checkpoint> {
        self.checkpoints.get(progress.next_checkpoint)
    }
}

impl Default for Track {
    fn default() -> Self {
        Self {
            trackers: vec![Tracker {
                source_object: None,
                x: 0,
                y: -200,
                z: 8000,
                radx: 1000,
                rady: 600,
                radz: 1500,
                xy: 0,
                zy: -15,
                skid: 0,
                damage: 1,
                notwall: false,
            }],
            checkpoints: vec![
                Checkpoint {
                    x: 0,
                    z: 14000,
                    axis: Axis::Z,
                    y: 250,
                },
                Checkpoint {
                    x: -6000,
                    z: 16000,
                    axis: Axis::X,
                    y: 250,
                },
                Checkpoint {
                    x: -8000,
                    z: 2000,
                    axis: Axis::Z,
                    y: 250,
                },
                Checkpoint {
                    x: -2000,
                    z: 0,
                    axis: Axis::X,
                    y: 250,
                },
            ],
            laps: 3,
            name: "Practice".into(),
            objects: Vec::new(),
            route: Vec::new(),
            ambush_spots: Vec::new(),
            ambush_traps: Vec::new(),
            repairs: Vec::new(),
            grid: Vec::new(),
            repair_limit: None,
            sky: [143, 186, 212],
            ground: [94, 110, 82],
            atmosphere: StageAtmosphere::default(),
            scenery: StageScenery::default(),
        }
    }
}

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frame(pub u32);
#[derive(Resource, Clone, Debug)]
pub(crate) struct Controls(pub(crate) Vec<Input>);
#[derive(Resource)]
struct HumanCount(usize);
#[derive(Resource)]
pub(crate) struct CarRoster(pub(crate) Vec<Arc<CarDefinition>>);

#[derive(Clone, Debug, PartialEq)]
pub struct CarSnapshot {
    pub id: PlayerId,
    pub body: Body,
    pub physics: VehicleDynamics,
    pub progress: Progress,
    pub wheels: Arc<[crate::model::Wheel]>,
    pub integration: crate::legacy_physics::Integration,
    pub ai: Option<crate::ai::AiState>,
}

impl CarSnapshot {
    /// Solid wall contact observed in the latest movement pass.
    #[must_use]
    pub fn touching_wall(&self) -> bool {
        self.integration.wall_contact
    }

    /// Contact point and outward normal in source coordinates.
    #[must_use]
    pub fn wall_contact(&self) -> Option<crate::legacy_physics::WallContact> {
        self.integration.wall_contact_location
    }

    /// Construct the unchanged starting-grid state without creating a simulation world.
    /// Used both for race entities and stationary menu cars.
    /// # Panics
    /// Panics if `id` is outside the roster.
    #[must_use]
    pub fn on_grid(
        track: &Track,
        definition: &CarDefinition,
        id: PlayerId,
        players: PlayerCount,
    ) -> Self {
        assert!(
            usize::from(id.0) < players.get(),
            "grid slot must belong to the roster"
        );
        let position = grid_position(track, usize::from(id.0));
        let geometry = definition.geometry();
        let mut physics = VehicleDynamics::for_geometry(geometry, definition.spec());
        physics.dominate.resize(players.get(), false);
        physics.caught.resize(players.get(), false);
        Self {
            id,
            body: Body {
                x: position.x as f32,
                y: (250 - geometry.grat) as f32,
                z: position.z as f32,
                xz: position.yaw as f32,
                xy: 0.0,
                zy: 0.0,
                wxz: 0.0,
                geometry,
                polygons: definition.model().polygons().clone(),
                max_radius: definition.model().max_radius(),
            },
            physics,
            progress: Progress {
                repair: RepairState {
                    remaining: track.repair_limit,
                    ..RepairState::default()
                },
                ..Progress::default()
            },
            wheels: definition.model().wheels().clone(),
            integration: crate::legacy_physics::Integration::default(),
            ai: None,
        }
    }

    /// Remaining protection from power decay, in active simulation seconds.
    /// The legacy solver can pause this reserve during stunts or at rest.
    #[must_use]
    pub fn power_reserve_seconds(&self) -> f32 {
        (self.physics.xtpower as f32 - self.integration.power_boost_remainder).max(0.0)
            / LEGACY_UPDATES_PER_SECOND
    }

    #[must_use]
    pub fn world_pose(&self) -> crate::world::WorldPose {
        self.body.world_pose()
    }

    /// Canonical position from the authoritative continuous solver pose.
    #[must_use]
    pub fn continuous_world_position(&self) -> [f32; 3] {
        [self.body.x, 250.0 - self.body.y, -self.body.z]
    }

    /// Canonical render angles from the authoritative continuous solver pose.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // Solver angles stay near a few revolutions.
    pub fn continuous_world_angles(&self) -> [f32; 3] {
        [self.body.xz, self.body.zy, -self.body.xy]
    }

    /// Direction of travel used by the original follow camera, in canonical
    /// world degrees. This deliberately differs from the chassis yaw while
    /// drifting or changing direction quickly.
    #[must_use]
    pub fn world_motion_yaw(&self) -> f32 {
        self.physics.cxz
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    /// State immediately before executing this frame.
    pub frame: u32,
    pub cars: Vec<CarSnapshot>,
    pub random: PhysicsRandom,
    pub race: RaceState,
    pub planning: crate::ai::PlanningClock,
}

/// An isolated ECS world makes the very same tick schedule usable by tests,
/// prediction, resimulation, and a headless server. Rendering entities are separate.
pub struct Simulation {
    world: World,
    schedule: Schedule,
    entities: Vec<Entity>,
    initial: Option<Box<Snapshot>>,
}

impl Default for Simulation {
    fn default() -> Self {
        Self::new(Track::default())
    }
}

impl Simulation {
    /// Build the exact seeded race that peers agreed to before accepting inputs.
    /// # Panics
    /// Panics only if the private validated-definition invariant is violated.
    #[must_use]
    pub fn from_definition(definition: &crate::definition::RaceDefinition) -> Self {
        let options = crate::legacy_physics::PhysicsOptions {
            experimental_scaling: definition.experimental_scaling(),
            contact_history: definition.contact_history(),
            scheduled_roughness: definition.scheduled_roughness(),
            java_bug_fixes: definition.java_bug_fixes(),
        };
        let mut simulation = Self::build(
            definition.track().clone(),
            definition.cars().to_vec(),
            options,
        )
        .expect("validated race definition");
        *simulation.world.resource_mut::<SimulationRandom>() =
            SimulationRandom(PhysicsRandom::new(definition.seed()));
        simulation.world.resource_mut::<TickRate>().0 = definition.tick_hz();
        simulation
            .world
            .resource_mut::<crate::ai::PlanningClock>()
            .set_interval(definition.ai_planning_interval_ticks());
        simulation.world.resource_mut::<HumanCount>().0 = definition.humans().get();
        for (id, driver) in definition.drivers().iter().enumerate() {
            if *driver == crate::definition::Driver::Ai {
                simulation
                    .world
                    .entity_mut(simulation.entities[id])
                    .insert((
                        crate::ai::AiState::new(
                            &definition.ai_profiles()[id - definition.humans().get()],
                        ),
                        crate::ai::Brain(
                            definition.ai_profiles()[id - definition.humans().get()].clone(),
                        ),
                        crate::ai::Decision::default(),
                        crate::ai::ControlIntent::default(),
                    ));
            }
        }
        simulation.initial = Some(Box::new(simulation.snapshot()));
        simulation
    }

    /// Tick-local AI task selections for diagnostics; these are derived outputs,
    /// not a second source of rollback state or privileged simulation controls.
    #[must_use]
    pub fn ai_plans(&self) -> Vec<(PlayerId, Option<crate::ai::TaskPlan>)> {
        self.entities
            .iter()
            .filter_map(|&entity| {
                Some((
                    *self.world.get::<PlayerId>(entity)?,
                    self.world.get::<crate::ai::Decision>(entity)?.0,
                ))
            })
            .collect()
    }
    /// # Panics
    /// Panics if the track has no checkpoints or no laps.
    #[must_use]
    pub fn new(track: Track) -> Self {
        Self::with_players(track, PlayerCount::default())
    }
    /// # Panics
    /// Panics if the track has no checkpoints or no laps.
    #[must_use]
    pub fn with_players(track: Track, players: PlayerCount) -> Self {
        let definition = CarDefinition::tornado();
        Self::with_cars(track, vec![definition; players.get()]).expect("validated roster")
    }

    /// Create a race from immutable car definitions in stable player-slot order.
    /// # Errors
    /// Rejects an empty roster or one exceeding the player-ID capacity.
    /// # Panics
    /// Panics if the track has no checkpoints or no laps.
    pub fn with_cars(
        track: Track,
        cars: Vec<Arc<CarDefinition>>,
    ) -> Result<Self, crate::roster::InvalidPlayerCount> {
        Self::build(
            track,
            cars,
            crate::legacy_physics::PhysicsOptions::default(),
        )
    }

    fn build(
        track: Track,
        cars: Vec<Arc<CarDefinition>>,
        options: crate::legacy_physics::PhysicsOptions,
    ) -> Result<Self, crate::roster::InvalidPlayerCount> {
        let players = PlayerCount::new(cars.len())?;
        assert!(!track.checkpoints.is_empty(), "a race needs checkpoints");
        assert!(track.laps > 0, "a race needs laps");
        let mut world = World::new();
        world.insert_resource(crate::ai::perception::TrackIndex::default());
        world.insert_resource(track);
        world.insert_resource(SimulationRandom(PhysicsRandom::default()));
        world.insert_resource(Frame::default());
        world.insert_resource(TickRate(TICK_HZ));
        world.insert_resource(options);
        world.insert_resource(FixedStep(crate::legacy_physics::Step::SOURCE));
        world.insert_resource(HumanCount(players.get()));
        world.init_resource::<crate::ai::Perception>();
        world.init_resource::<crate::ai::PlanningClock>();
        world.init_resource::<crate::ai::clock::Runtime>();
        world.insert_resource(Controls(vec![Input::NEUTRAL; players.get()]));
        let entities = (0..players.get())
            .map(|id| {
                let id = PlayerId(u8::try_from(id).expect("validated roster"));
                let car = CarSnapshot::on_grid(
                    world.resource::<Track>(),
                    &cars[usize::from(id.0)],
                    id,
                    players,
                );
                world
                    .spawn((
                        id,
                        VehicleBody(car.body),
                        VehiclePhysics(car.physics),
                        car.progress,
                        IntegrationState(car.integration),
                    ))
                    .id()
            })
            .collect();
        world.insert_resource(CarRoster(cars));
        world.insert_resource(RaceState::default());
        let mut schedule = Schedule::default();
        // This ordered tick can run inside an outer Bevy system. Do not block
        // the shared worker pool waiting for a second parallel ECS executor.
        schedule.set_executor(bevy_ecs::schedule::SingleThreadedExecutor::new());
        schedule.configure_sets(
            (
                crate::ai::AiSystems::Sense,
                crate::ai::AiSystems::Think,
                crate::ai::AiSystems::Control,
                crate::ai::AiSystems::Act,
            )
                .chain(),
        );
        schedule.add_systems(
            (
                crate::ai::sense.in_set(crate::ai::AiSystems::Sense),
                crate::ai::clock::complete,
                crate::ai::think.in_set(crate::ai::AiSystems::Think),
                crate::ai::control.in_set(crate::ai::AiSystems::Control),
                crate::ai::act.in_set(crate::ai::AiSystems::Act),
                crate::ai::clock::launch,
                neutralize_controls_after_finish,
                collide,
                drive,
                advance_race,
                crate::rules::repair_cars,
                crate::rules::finish_stunts,
                crate::rules::update_results,
                advance_frame,
            )
                .chain(),
        );
        let mut simulation = Self {
            world,
            schedule,
            entities,
            initial: None,
        };
        simulation.initial = Some(Box::new(simulation.snapshot()));
        Ok(simulation)
    }
    #[cfg(test)]
    pub(crate) fn hold_ai_planning(&mut self, gate: async_channel::Receiver<()>) {
        self.world.resource_mut::<crate::ai::clock::Runtime>().hold = Some(gate);
    }
    #[cfg(test)]
    pub(crate) fn finish_ai_planning(&mut self) {
        crate::ai::clock::finish_for_test(&mut self.world);
    }
    /// Read-only observations sampled before movement in the most recent AI tick.
    /// Empty before the first tick. These views are reconstructed during rollback.
    #[must_use]
    pub fn ai_observations(&self) -> &[crate::ai::Observation] {
        self.world.resource::<crate::ai::Perception>().cars()
    }

    /// Inputs actually applied by the latest tick, including generated bot controls.
    /// Initially neutral. Read-only; diagnostics can replay motion without rerunning AI.
    /// This diagnostic view is not snapshot state: after loading a snapshot, read
    /// it only after executing the next tick.
    #[must_use]
    pub fn last_inputs(&self) -> &[Input] {
        &self.world.resource::<Controls>().0
    }
    /// Run one fixed tick. Terminal races continue simulating with neutral driving
    /// controls while still accepting restart votes.
    /// # Panics
    /// Panics before advancing if inputs do not match the frozen human roster.
    /// AI inputs are generated inside the tick schedule.
    pub fn step(&mut self, inputs: impl AsRef<[Input]>) {
        let timing = self.motion_timing();
        self.step_with_timing(inputs.as_ref(), timing);
    }
    /// Advance exactly one original `Mad.drive` update.
    ///
    /// This is for source-parity fixtures and legacy update recordings. Runtime
    /// play should use [`Self::step`], which adapts to the configured fixed rate.
    pub fn step_legacy_reference(&mut self, inputs: impl AsRef<[Input]>) {
        self.step_with_timing(inputs.as_ref(), crate::legacy_physics::Step::SOURCE);
    }
    #[tracing::instrument(
        target = "nfm_sim::tick",
        name = "simulation_step",
        skip_all,
        level = "trace"
    )]
    fn step_with_timing(&mut self, inputs: &[Input], timing: crate::legacy_physics::Step) {
        assert_eq!(
            inputs.len(),
            self.human_count(),
            "human input roster mismatch"
        );
        if self.manage_round(inputs) {
            return;
        }
        self.world.resource_mut::<Controls>().0[..inputs.len()].clone_from_slice(inputs);
        self.world.resource_mut::<FixedStep>().0 = timing;
        self.schedule.run(&mut self.world);
    }
    fn manage_round(&mut self, inputs: &[Input]) -> bool {
        let hz = self.tick_hz();
        let mut race = self.world.resource_mut::<RaceState>();
        for (slot, input) in inputs.iter().enumerate() {
            if input.restart() == Some(race.restart.round) {
                race.restart
                    .votes
                    .insert(PlayerId(u8::try_from(slot).expect("validated roster")));
            }
        }
        if race.restart.votes.len() == inputs.len() {
            let round = race.restart.round.wrapping_add(1);
            let frame = self.frame() + 1;
            let initial = self.initial.as_ref().expect("initial race state").clone();
            self.restore(&initial);
            let ticks = self.tick_hz() * 4;
            let mut race = self.world.resource_mut::<RaceState>();
            race.restart.round = round;
            race.restart.start_ticks = ticks;
            self.world.resource_mut::<Frame>().0 = frame;
            return true;
        }
        if race.restart.start_ticks > 0 {
            let hold = race.restart.start_ticks > hz;
            self.world.resource_mut::<RaceState>().restart.start_ticks -= 1;
            if hold {
                self.world.resource_mut::<Frame>().0 += 1;
                return true;
            }
        }
        false
    }
    #[must_use]
    pub(crate) fn restart_round(&self) -> u32 {
        self.world.resource::<RaceState>().restart.round
    }
    #[must_use]
    pub fn tick_hz(&self) -> u32 {
        self.world.resource::<TickRate>().0
    }
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.world.resource::<RaceState>().outcome.is_finished()
    }
    #[must_use]
    pub fn human_count(&self) -> usize {
        self.world.resource::<HumanCount>().0
    }
    #[must_use]
    pub fn player_count(&self) -> usize {
        self.entities.len()
    }
    #[must_use]
    pub fn frame(&self) -> u32 {
        self.world.resource::<Frame>().0
    }
    pub(crate) fn motion_timing(&self) -> crate::legacy_physics::Step {
        let physics = *self
            .world
            .resource::<crate::legacy_physics::PhysicsOptions>();
        crate::legacy_physics::Step::at(self.world.resource::<TickRate>().0)
            .with_experimental_scaling(physics.experimental_scaling)
            .with_contact_history(physics.contact_history)
            .with_scheduled_roughness(physics.scheduled_roughness)
            .with_java_bug_fixes(physics.java_bug_fixes)
    }
    /// Fork one vehicle's motion using this race's actual timing/options/random state.
    /// Other cars' collisions, repairs and race progression are outside this forecast.
    #[must_use]
    pub fn forecast(&self, player: PlayerId) -> Option<crate::forecast::MotionForecast<'_>> {
        let entity = *self.entities.get(usize::from(player.0))?;
        let source = crate::forecast::MotionSource {
            body: &self.world.get::<VehicleBody>(entity)?.0,
            dynamics: &self.world.get::<VehiclePhysics>(entity)?.0,
            integration: &self.world.get::<IntegrationState>(entity)?.0,
            random: &self.world.get_resource::<SimulationRandom>()?.0,
            timing: self.motion_timing(),
        };
        Some(source.capture(
            self.world.get_resource::<Track>()?,
            self.world.get_resource::<CarRoster>()?.0[usize::from(player.0)].spec(),
        ))
    }
    /// # Panics
    /// Panics if the internal fixed-roster component invariant is violated.
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        Self::capture(&self.world, &self.entities)
    }
    pub(crate) fn capture(world: &World, entities: &[Entity]) -> Snapshot {
        Snapshot {
            frame: world.resource::<Frame>().0,
            planning: world.resource::<crate::ai::PlanningClock>().clone(),
            race: world.resource::<RaceState>().clone(),
            random: world.resource::<SimulationRandom>().0.clone(),
            cars: entities
                .iter()
                .map(|&e| CarSnapshot {
                    id: *world.get::<PlayerId>(e).expect("fixed roster"),
                    ai: world.get::<crate::ai::AiState>(e).cloned(),
                    wheels: world.resource::<CarRoster>().0
                        [usize::from(world.get::<PlayerId>(e).expect("fixed roster").0)]
                    .model()
                    .wheels()
                    .clone(),
                    integration: world
                        .get::<IntegrationState>(e)
                        .expect("fixed roster")
                        .0
                        .clone(),
                    body: world.get::<VehicleBody>(e).expect("fixed roster").0.clone(),
                    physics: world
                        .get::<VehiclePhysics>(e)
                        .expect("fixed roster")
                        .0
                        .clone(),
                    progress: world.get::<Progress>(e).expect("fixed roster").clone(),
                })
                .collect(),
        }
    }
    pub(crate) fn compatible_snapshot(&self, state: &Snapshot) -> bool {
        state.cars.len() == self.entities.len()
            && (state.cars.iter().all(|car| car.ai.is_none())
                || self
                    .world
                    .resource::<crate::ai::PlanningClock>()
                    .compatible(&state.planning))
            && state.cars.iter().enumerate().all(|(id, car)| {
                usize::from(car.id.0) == id
                    && match (
                        &car.ai,
                        self.world.get::<crate::ai::Brain>(self.entities[id]),
                    ) {
                        (None, None) => true,
                        (Some(ai), Some(brain)) => ai.compatible(&brain.0),
                        _ => false,
                    }
            })
    }
    pub(crate) fn restore(&mut self, state: &Snapshot) {
        assert!(
            self.compatible_snapshot(state),
            "snapshot roster, controller layout or AI clock mismatch"
        );
        *self.world.resource_mut::<crate::ai::PlanningClock>() = state.planning.clone();
        self.world
            .resource_mut::<crate::ai::clock::Runtime>()
            .invalidate();
        for car in &state.cars {
            if let Some(ai) = &car.ai {
                *self
                    .world
                    .get_mut::<crate::ai::AiState>(self.entities[usize::from(car.id.0)])
                    .expect("fixed AI roster") = ai.clone();
            }
            self.world
                .entity_mut(self.entities[usize::from(car.id.0)])
                .insert((
                    VehicleBody(car.body.clone()),
                    VehiclePhysics(car.physics.clone()),
                    car.progress.clone(),
                    IntegrationState(car.integration.clone()),
                ));
        }
        *self.world.resource_mut::<RaceState>() = state.race.clone();
        self.world.resource_mut::<Frame>().0 = state.frame;
        *self.world.resource_mut::<SimulationRandom>() = SimulationRandom(state.random.clone());
    }
}

#[tracing::instrument(
    target = "nfm_sim::tick",
    name = "race_neutralize",
    skip_all,
    level = "trace"
)]
fn neutralize_controls_after_finish(state: Res<RaceState>, mut controls: ResMut<Controls>) {
    if state.outcome.is_finished() {
        controls.0.fill(Input::NEUTRAL);
    }
}

#[tracing::instrument(
    target = "nfm_sim::tick",
    name = "physics_drive",
    skip_all,
    level = "trace"
)]
fn drive(
    controls: Res<Controls>,
    roster: Res<CarRoster>,
    track: Res<Track>,
    mut random: ResMut<SimulationRandom>,
    step: Res<FixedStep>,
    mut cars: Query<(
        &PlayerId,
        &mut VehicleBody,
        &mut VehiclePhysics,
        &mut IntegrationState,
    )>,
) {
    let mut ordered = cars.iter_mut().collect::<Vec<_>>();
    ordered.sort_unstable_by_key(|(id, _, _, _)| **id);
    for (id, mut body, mut dynamics, mut integration) in ordered {
        let mut motion_step = crate::legacy_physics::MotionStep::new(step.0, &mut integration);
        crate::legacy_physics::advance_motion(
            &mut dynamics,
            &mut body,
            controls.0[usize::from(id.0)],
            roster.0[usize::from(id.0)].spec(),
            &track.trackers,
            &mut random,
            &mut motion_step,
        );
    }
}
#[tracing::instrument(
    target = "nfm_sim::tick",
    name = "race_progress",
    skip_all,
    level = "trace"
)]
fn advance_race(
    frame: Res<Frame>,
    race: Res<RaceState>,
    track: Res<Track>,
    mut cars: Query<(&VehicleBody, &VehiclePhysics, &mut Progress)>,
) {
    if race.outcome.is_finished() {
        return;
    }
    for (body, dynamics, mut progress) in &mut cars {
        crate::rules::advance_progress(&mut progress, body, dynamics, &track, frame.0);
    }
}

#[tracing::instrument(
    target = "nfm_sim::tick",
    name = "race_frame",
    skip_all,
    level = "trace"
)]
fn advance_frame(mut frame: ResMut<Frame>) {
    frame.0 += 1;
}

#[cfg(test)]
fn tracks_car_contacts(policy: CarImpact) -> bool {
    matches!(
        policy,
        CarImpact::Single
            | CarImpact::Outward
            | CarImpact::Relative
            | CarImpact::Share(_)
            | CarImpact::Encounter(_)
            | CarImpact::Ramp {
                follow_only: true,
                ..
            }
    )
}

#[tracing::instrument(
    target = "nfm_sim::tick",
    name = "physics_collide",
    skip_all,
    level = "trace"
)]
fn collide(
    frame: Res<Frame>,
    roster: Res<CarRoster>,
    timing: Res<FixedStep>,
    mut random: ResMut<SimulationRandom>,
    #[cfg(test)] mut current: Local<Vec<CarContacts>>,
    mut cars: Query<(
        &PlayerId,
        &mut VehicleBody,
        &mut VehiclePhysics,
        &mut IntegrationState,
        &mut Progress,
    )>,
) {
    let mut ordered = cars.iter_mut().collect::<Vec<_>>();
    ordered.sort_unstable_by_key(|(id, _, _, _, _)| **id);
    // Rebuild from both directed passes. Only the preceding tick's contacts
    // live in the snapshot. Scratch must start empty even during rollback.
    #[cfg(test)]
    let track_contacts = tracks_car_contacts(timing.car_impact);
    #[cfg(test)]
    if track_contacts {
        current.clear();
        current.resize(ordered.len(), CarContacts::default());
    }
    for i in 0..ordered.len() {
        for j in 0..ordered.len() {
            if i == j {
                continue;
            }
            let response = timing.0;
            #[cfg(test)]
            let (response, lo, hi, held) = {
                let mut response = response;
                let (lo, hi) = (i.min(j), i.max(j));
                let held = track_contacts
                    && (ordered[lo].3.car_contacts.contains(hi) || current[lo].contains(hi));
                response.car_impact = match (timing.car_impact, held) {
                    (CarImpact::Single, true) => CarImpact::Sustained,
                    (CarImpact::Encounter(method), true) => CarImpact::Fractional(method),
                    (CarImpact::Share(_), true)
                    | (
                        CarImpact::Encounter(_)
                        | CarImpact::Ramp {
                            follow_only: true, ..
                        }
                        | CarImpact::Outward
                        | CarImpact::Relative,
                        false,
                    ) => CarImpact::Original,
                    (policy, _) => policy,
                };
                (response, lo, hi, held)
            };
            let (a, b) = if i < j {
                let (left, right) = ordered.split_at_mut(j);
                (&mut left[i], &mut right[0])
            } else {
                let (left, right) = ordered.split_at_mut(i);
                (&mut right[0], &mut left[j])
            };
            let (id, body, dynamics, integration, progress) = a;
            let (other_id, other_body, other_mad, _, other_progress) = b;
            #[cfg(test)]
            let mut transferred = false;
            let contact = crate::legacy_physics::collide_with_history(
                dynamics,
                body,
                other_mad,
                other_body,
                [usize::from(id.0), usize::from(other_id.0)],
                [
                    roster.0[usize::from(id.0)].spec(),
                    roster.0[usize::from(other_id.0)].spec(),
                ],
                &mut random,
                response,
                integration,
                #[cfg(test)]
                &mut transferred,
            );
            #[cfg(test)]
            let remember_overlap = match timing.car_impact {
                // Only a shove spends entry. Retain it through wheel gaps
                // while Java remembers the dominance decision.
                CarImpact::Encounter(_) => (held || transferred) && dynamics.caught[j],
                CarImpact::Share(crate::legacy_physics::collision_trace::Reach::Encounter) => {
                    contact || (held && dynamics.caught[j])
                }
                _ => track_contacts && contact,
            };
            #[cfg(test)]
            if remember_overlap {
                current[lo].insert(hi);
            }
            if contact {
                if !dynamics.is_destroyed() {
                    progress.last_collision = Some(CollisionCredit {
                        player: **other_id,
                        frame: frame.0,
                    });
                }
                if !other_mad.is_destroyed() {
                    other_progress.last_collision = Some(CollisionCredit {
                        player: **id,
                        frame: frame.0,
                    });
                }
            }
        }
    }
    #[cfg(test)]
    if track_contacts {
        for (car, contacts) in ordered.iter_mut().zip(current.iter()) {
            car.3.car_contacts = *contacts;
        }
    }
}

fn grid_position(track: &Track, id: usize) -> crate::stage::GridPosition {
    if let Some(&position) = track.grid.get(id) {
        return position;
    }
    crate::stage::GridPosition {
        x: if id.is_multiple_of(2) { -300 } else { 300 },
        z: -i32::try_from(id / 2).expect("bounded roster") * 600,
        yaw: 0,
    }
}

#[cfg(test)]
mod ai_repair_tests;
#[cfg(test)]
mod contact_history_tests;
#[cfg(test)]
mod continuous_tests;
#[cfg(all(test, feature = "legacy-oracle"))]
mod halfpipe_seam_tests;
#[cfg(test)]
mod jump_tests;
#[cfg(test)]
mod rate_reports;
#[cfg(test)]
mod rough_diagnostics;
#[cfg(test)]
mod rough_recovery_tests;
#[cfg(test)]
mod scheduled_roughness_tests;
#[cfg(test)]
mod test_content;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod timestep_tests;
#[cfg(test)]
mod wall_contact_tests;

#[cfg(test)]
mod car_contact_tests;
#[cfg(test)]
mod contact_scaling_tests;

#[cfg(test)]
mod contact_response_tests;

#[cfg(test)]
mod air_control_tests;

#[cfg(test)]
mod reconstruction_tests;

#[cfg(test)]
mod contact_reentry_tests;

#[cfg(test)]
mod partial_support_tests;

#[cfg(test)]
mod gravity_tests;

#[cfg(test)]
mod grip_sampling_tests;

#[cfg(test)]
mod timing_tests {
    use super::*;
    use bevy_ecs::system::RunSystemOnce;

    #[test]
    fn lap_timing_counts_completed_steps_and_survives_restore() {
        let definition =
            crate::definition::RaceDefinition::practice(crate::roster::PlayerCount::default());
        let mut sim = Simulation::from_definition(&definition);
        let mut world = World::new();
        world.insert_resource(RaceState::default());
        world.insert_resource(Track {
            checkpoints: vec![Checkpoint {
                x: 0,
                z: 0,
                y: 0,
                axis: Axis::Z,
            }],
            laps: 3,
            ..Track::default()
        });
        let car = sim.snapshot().cars.remove(0);
        let mut body = car.body;
        body.x = 0.0;
        body.y = 0.0;
        body.z = 0.0;
        let entity = world
            .spawn((
                VehicleBody(body),
                VehiclePhysics(car.physics),
                Progress::default(),
            ))
            .id();
        for (frame, best) in [(9, 10), (24, 10), (30, 6)] {
            world.insert_resource(Frame(frame));
            world.get_mut::<Progress>(entity).unwrap().elapsed_ticks = frame;
            world.run_system_once(advance_race).unwrap();
            assert_eq!(
                world.get::<Progress>(entity).unwrap().best_lap_ticks,
                Some(best)
            );
        }
        let progress = world.get::<Progress>(entity).unwrap().clone();
        assert_eq!(progress.finished_at, Some(30));
        assert_eq!(progress.lap_started_at, 31);
        world.insert_resource(Frame(80));
        world.run_system_once(advance_race).unwrap();
        assert_eq!(world.get::<Progress>(entity).unwrap(), &progress);
        let mut snapshot = sim.snapshot();
        snapshot.cars[0].progress = progress;
        sim.restore(&snapshot);
        assert_eq!(sim.snapshot(), snapshot);
        sim.step([Input::NEUTRAL.with_restart(0); 2]);
        assert_eq!(sim.snapshot().cars[0].progress.best_lap_ticks, None);
        assert_eq!(sim.snapshot().cars[0].progress.elapsed_ticks, 0);
    }
}
