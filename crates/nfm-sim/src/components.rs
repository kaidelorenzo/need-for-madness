//! ECS ownership adapters. The legacy solver itself uses ordinary Rust values.
use crate::legacy_physics::{Body, Integration, PhysicsRandom, Step, VehicleDynamics};
use bevy_ecs::prelude::{Component, Resource};
use std::ops::{Deref, DerefMut};

#[derive(Component)]
pub(crate) struct VehicleBody(pub Body);
impl Deref for VehicleBody {
    type Target = Body;
    fn deref(&self) -> &Body {
        &self.0
    }
}
impl DerefMut for VehicleBody {
    fn deref_mut(&mut self) -> &mut Body {
        &mut self.0
    }
}

#[derive(Component)]
pub(crate) struct VehiclePhysics(pub VehicleDynamics);
impl Deref for VehiclePhysics {
    type Target = VehicleDynamics;
    fn deref(&self) -> &VehicleDynamics {
        &self.0
    }
}
impl DerefMut for VehiclePhysics {
    fn deref_mut(&mut self) -> &mut VehicleDynamics {
        &mut self.0
    }
}

#[derive(Resource)]
pub(crate) struct SimulationRandom(pub PhysicsRandom);
impl Deref for SimulationRandom {
    type Target = PhysicsRandom;
    fn deref(&self) -> &PhysicsRandom {
        &self.0
    }
}
impl DerefMut for SimulationRandom {
    fn deref_mut(&mut self) -> &mut PhysicsRandom {
        &mut self.0
    }
}

#[derive(Component)]
pub(crate) struct IntegrationState(pub Integration);
impl Deref for IntegrationState {
    type Target = Integration;
    fn deref(&self) -> &Integration {
        &self.0
    }
}
impl DerefMut for IntegrationState {
    fn deref_mut(&mut self) -> &mut Integration {
        &mut self.0
    }
}

#[derive(Resource)]
pub(crate) struct FixedStep(pub Step);
impl Deref for FixedStep {
    type Target = Step;
    fn deref(&self) -> &Step {
        &self.0
    }
}
