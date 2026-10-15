//! Race rules are ECS state, independent from the legacy movement implementation.
// Bevy systems receive their SystemParam values by value.
#![allow(clippy::needless_pass_by_value)]
use crate::car::CarDefinition;
use crate::components::{
    FixedStep, IntegrationState, SimulationRandom, VehicleBody, VehiclePhysics,
};
use crate::input::Input;
use crate::legacy_physics::PhysicsRandom;
use crate::legacy_physics::{Body, Tracker, VehicleDynamics};
pub use crate::rules::{Outcome, RaceState, RepairState, Victory};
use bevy_ecs::prelude::*;
use std::sync::Arc;

use crate::roster::PlayerCount;
/// Original simulation values advance once per frame. Never multiply them by delta time.
pub const TICK_HZ: u32 = 30;

#[derive(Resource)]
struct TickRate(u32);

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PlayerId(pub u8);

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub next_checkpoint: usize,
    pub completed_laps: u8,
    pub finished_at: Option<u32>,
    pub eliminated_at: Option<u32>,
    pub repair: RepairState,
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

#[derive(Resource, Clone, Debug)]
pub struct Track {
    pub trackers: Vec<Tracker>,
    pub checkpoints: Vec<Checkpoint>,
    pub laps: u8,
    pub name: String,
    pub objects: Vec<crate::stage::PlacedObject>,
    pub route: Vec<crate::stage::RoutePoint>,
    pub repairs: Vec<crate::stage::RepairStation>,
    pub grid: Vec<crate::stage::GridPosition>,
    pub repair_limit: Option<u8>,
    pub sky: [u8; 3],
    pub ground: [u8; 3],
}

impl Default for Track {
    fn default() -> Self {
        Self {
            trackers: vec![Tracker {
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
            repairs: Vec::new(),
            grid: Vec::new(),
            repair_limit: None,
            sky: [143, 186, 212],
            ground: [94, 110, 82],
        }
    }
}

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frame(pub u32);
#[derive(Resource, Clone, Debug)]
struct Controls(Vec<Input>);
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
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    /// State immediately before executing this frame.
    pub frame: u32,
    pub cars: Vec<CarSnapshot>,
    pub random: PhysicsRandom,
    pub race: RaceState,
}

/// An isolated ECS world makes the very same tick schedule usable by tests,
/// prediction, resimulation, and a headless server. Rendering entities are separate.
pub struct Simulation {
    world: World,
    schedule: Schedule,
    entities: Vec<Entity>,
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
        let mut simulation =
            Self::with_cars(definition.track().clone(), definition.cars().to_vec())
                .expect("validated race definition");
        *simulation.world.resource_mut::<SimulationRandom>() =
            SimulationRandom(PhysicsRandom::new(definition.seed()));
        simulation.world.resource_mut::<TickRate>().0 = definition.tick_hz();
        simulation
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
        let players = PlayerCount::new(cars.len())?;
        assert!(!track.checkpoints.is_empty(), "a race needs checkpoints");
        assert!(track.laps > 0, "a race needs laps");
        let mut world = World::new();
        world.insert_resource(track);
        world.insert_resource(SimulationRandom(PhysicsRandom::default()));
        world.insert_resource(Frame::default());
        world.insert_resource(TickRate(TICK_HZ));
        world.insert_resource(FixedStep(crate::legacy_physics::Step::LEGACY));
        world.insert_resource(Controls(vec![Input::NEUTRAL; players.get()]));
        let entities = (0..players.get())
            .map(|id| {
                let definition = &cars[id];
                let geometry = definition.geometry();
                world
                    .spawn((
                        PlayerId(u8::try_from(id).expect("validated roster")),
                        VehicleBody(Body {
                            x: grid_position(world.resource::<Track>(), id).x,
                            y: 250 - geometry.grat,
                            z: grid_position(world.resource::<Track>(), id).z,
                            xz: grid_position(world.resource::<Track>(), id).yaw,
                            xy: 0,
                            zy: 0,
                            wxz: 0,
                            geometry,
                            polygons: definition.model().polygons().clone(),
                            max_radius: definition.model().max_radius(),
                        }),
                        VehiclePhysics({
                            let mut dynamics =
                                VehicleDynamics::for_geometry(geometry, definition.spec());
                            dynamics.dominate.resize(players.get(), false);
                            dynamics.caught.resize(players.get(), false);
                            dynamics
                        }),
                        Progress {
                            repair: RepairState {
                                remaining: world.resource::<Track>().repair_limit,
                                ..RepairState::default()
                            },
                            ..Progress::default()
                        },
                        IntegrationState(crate::legacy_physics::Integration {
                            contacts: vec![false; players.get()],
                            ..Default::default()
                        }),
                    ))
                    .id()
            })
            .collect();
        world.insert_resource(CarRoster(cars));
        world.insert_resource(RaceState::default());
        let mut schedule = Schedule::default();
        schedule.add_systems(
            (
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
        Ok(Self {
            world,
            schedule,
            entities,
        })
    }
    /// # Panics
    /// Panics before advancing if inputs do not match the frozen roster.
    pub fn step(&mut self, inputs: impl AsRef<[Input]>) {
        let inputs = inputs.as_ref();
        assert_eq!(inputs.len(), self.entities.len(), "input roster mismatch");
        self.world
            .resource_mut::<Controls>()
            .0
            .clone_from_slice(inputs);
        self.world.resource_mut::<FixedStep>().0 =
            crate::legacy_physics::Step::at(self.frame(), self.world.resource::<TickRate>().0);
        self.schedule.run(&mut self.world);
    }
    #[must_use]
    pub fn tick_hz(&self) -> u32 {
        self.world.resource::<TickRate>().0
    }
    #[must_use]
    pub fn player_count(&self) -> usize {
        self.entities.len()
    }
    #[must_use]
    pub fn frame(&self) -> u32 {
        self.world.resource::<Frame>().0
    }
    /// # Panics
    /// Panics if the internal fixed-roster component invariant is violated.
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            frame: self.frame(),
            race: self.world.resource::<RaceState>().clone(),
            random: self.world.resource::<SimulationRandom>().0.clone(),
            cars: self
                .entities
                .iter()
                .map(|&e| CarSnapshot {
                    id: *self.world.get::<PlayerId>(e).expect("fixed roster"),
                    wheels: self.world.resource::<CarRoster>().0
                        [usize::from(self.world.get::<PlayerId>(e).expect("fixed roster").0)]
                    .model()
                    .wheels()
                    .clone(),
                    integration: self
                        .world
                        .get::<IntegrationState>(e)
                        .expect("fixed roster")
                        .0
                        .clone(),
                    body: self
                        .world
                        .get::<VehicleBody>(e)
                        .expect("fixed roster")
                        .0
                        .clone(),
                    physics: self
                        .world
                        .get::<VehiclePhysics>(e)
                        .expect("fixed roster")
                        .0
                        .clone(),
                    progress: self.world.get::<Progress>(e).expect("fixed roster").clone(),
                })
                .collect(),
        }
    }
    pub(crate) fn restore(&mut self, state: &Snapshot) {
        assert_eq!(state.cars.len(), self.entities.len());
        for car in &state.cars {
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
fn advance_race(
    frame: Res<Frame>,
    track: Res<Track>,
    mut cars: Query<(&VehicleBody, &VehiclePhysics, &mut Progress)>,
) {
    for (body, dynamics, mut progress) in &mut cars {
        if progress.finished_at.is_some() || dynamics.is_destroyed() {
            continue;
        }
        // The original scans checkpoint indices once, allowing consecutive gates
        // in the same tick but never a second scan after wrapping a lap.
        let start = progress.next_checkpoint;
        for index in start..track.checkpoints.len() {
            if !crate::rules::crossed_checkpoint(body, dynamics, &track.checkpoints[index]) {
                break;
            }
            progress.next_checkpoint += 1;
            if progress.next_checkpoint == track.checkpoints.len() {
                progress.next_checkpoint = 0;
                progress.completed_laps += 1;
                if progress.completed_laps == track.laps {
                    progress.finished_at = Some(frame.0);
                }
                break;
            }
        }
    }
}

fn advance_frame(mut frame: ResMut<Frame>) {
    frame.0 += 1;
}

fn collide(
    roster: Res<CarRoster>,
    step: Res<FixedStep>,
    mut random: ResMut<SimulationRandom>,
    mut cars: Query<(
        &PlayerId,
        &mut VehicleBody,
        &mut VehiclePhysics,
        &mut IntegrationState,
    )>,
) {
    let mut ordered = cars.iter_mut().collect::<Vec<_>>();
    ordered.sort_unstable_by_key(|(id, _, _, _)| **id);
    if step.legacy_start {
        for (_, _, _, integration) in &mut ordered {
            integration.contacts.fill(false);
        }
    }
    for i in 0..ordered.len() {
        for j in 0..ordered.len() {
            if i == j {
                continue;
            }
            let (a, b) = if i < j {
                let (left, right) = ordered.split_at_mut(j);
                (&mut left[i], &mut right[0])
            } else {
                let (left, right) = ordered.split_at_mut(i);
                (&mut right[0], &mut left[j])
            };
            let (id, body, dynamics, integration) = a;
            let (other_id, other_body, other_mad, _) = b;
            if integration.contacts[usize::from(other_id.0)] {
                continue;
            }
            integration.contacts[usize::from(other_id.0)] = crate::legacy_physics::collide(
                dynamics,
                body,
                other_mad,
                other_body,
                usize::from(other_id.0),
                [
                    roster.0[usize::from(id.0)].spec(),
                    roster.0[usize::from(other_id.0)].spec(),
                ],
                &mut random,
            );
        }
    }
}

/// A deterministic practice driver. Its decisions become ordinary input frames;
/// it is never run speculatively inside a physics tick or on a multiplayer peer.
///
/// # Panics
/// Panics if `player` is outside the roster or a checkpoint index is invalid.
#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub fn practice_input(snapshot: &Snapshot, track: &Track, player: usize) -> Input {
    let car = &snapshot.cars[player];
    if car.progress.finished_at.is_some() {
        return Input::NEUTRAL;
    }
    let cp = &track.checkpoints[car.progress.next_checkpoint];
    let dx = f64::from(cp.x - car.body.x);
    let dz = f64::from(cp.z - car.body.z);
    let desired = (libm::atan2(-dx, dz) / 0.017_453_292_519_943_295) as i32;
    let error = (desired - car.body.xz + 180).rem_euclid(360) - 180;
    let distance = libm::sqrt(dx * dx + dz * dz);
    let limit = if error.abs() > 35 || distance < 1800.0 {
        70.0
    } else {
        180.0
    };
    let mut bits = if car.physics.speed > limit {
        Input::DOWN
    } else {
        Input::UP
    };
    if error > 5 {
        bits |= Input::LEFT;
    } else if error < -5 {
        bits |= Input::RIGHT;
    }
    Input::from_bits(bits).expect("known controls")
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
mod tests;
#[cfg(test)]
mod timestep_tests;
