use super::{
    Context, ControllerKind, DriveGoal, GoalKind,
    ambush::AmbushMemory,
    combat::CombatMemory,
    config::{self, Controller, Goal},
    driving::DrivingMemory,
    navigation::Navigation,
    power::PowerMemory,
    recovery::RecoveryMemory,
    repair::RepairMemory,
    stunts::StuntMemory,
};
use crate::{digest::Digest, input::Input};
use bevy_ecs::prelude::Component;
#[derive(Clone, Debug, PartialEq, Eq)]
enum GoalState {
    Race(Navigation),
    Repair(RepairMemory),
    Power(PowerMemory),
    Combat(CombatMemory),
    Ambush(AmbushMemory),
}
#[derive(Clone, Debug, PartialEq, Eq)]
enum ControlState {
    Recover(RecoveryMemory),
    Stunts(StuntMemory),
    Drive(DrivingMemory),
}
/// Per-behavior memory, including inactive behaviors. No transient intent or perception is saved.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct AiState {
    goals: Vec<GoalState>,
    controllers: Vec<ControlState>,
    goal: Option<GoalKind>,
    controller: Option<ControllerKind>,
}
impl AiState {
    pub(crate) fn new(profile: &config::Profile) -> Self {
        Self {
            goals: profile
                .goals
                .iter()
                .map(|goal| match goal {
                    Goal::Race(_) => GoalState::Race(Navigation::default()),
                    Goal::Repair(_) => GoalState::Repair(RepairMemory::default()),
                    Goal::Power(_) => GoalState::Power(PowerMemory::default()),
                    Goal::Combat(_) => GoalState::Combat(CombatMemory::default()),
                    Goal::Ambush(_) => GoalState::Ambush(AmbushMemory::default()),
                })
                .collect(),
            controllers: profile
                .controllers
                .iter()
                .map(|controller| match controller {
                    Controller::Recover(_) => ControlState::Recover(RecoveryMemory::default()),
                    Controller::Stunts(_) => ControlState::Stunts(StuntMemory::default()),
                    Controller::Drive(config) => ControlState::Drive(DrivingMemory::new(config)),
                })
                .collect(),
            goal: None,
            controller: None,
        }
    }
    #[must_use]
    pub fn goal(&self) -> Option<GoalKind> {
        self.goal
    }
    #[must_use]
    pub fn controller(&self) -> Option<ControllerKind> {
        self.controller
    }
    pub(super) fn select_goal(
        &mut self,
        ctx: &Context<'_>,
        profile: &config::Profile,
    ) -> Option<DriveGoal> {
        self.goal = None;
        for (config, state) in profile.goals.iter().zip(&mut self.goals) {
            match (config, state) {
                (Goal::Repair(config), GoalState::Repair(state)) => state.observe(ctx, config),
                (Goal::Power(config), GoalState::Power(state)) => state.observe(ctx, config),
                (Goal::Combat(_), GoalState::Combat(state)) => state.observe(),
                (Goal::Ambush(_), GoalState::Ambush(state)) => state.observe(),
                _ => {}
            }
        }
        if !ctx.active() {
            return None;
        }
        for (config, state) in profile.goals.iter().zip(&mut self.goals) {
            let goal = match (config, state) {
                (Goal::Race(config), GoalState::Race(state)) => Some(state.goal(ctx, config)),
                (Goal::Repair(config), GoalState::Repair(state)) => state.goal(ctx, config),
                (Goal::Power(config), GoalState::Power(state)) => state.goal(
                    ctx,
                    config,
                    profile.controllers.iter().find_map(|c| {
                        if let Controller::Stunts(s) = c {
                            Some(s)
                        } else {
                            None
                        }
                    }),
                ),
                (Goal::Combat(config), GoalState::Combat(state)) => state.goal(ctx, config),
                (Goal::Ambush(config), GoalState::Ambush(state)) => state.goal(ctx, config),
                _ => unreachable!("validated behavior layout"),
            };
            if let Some(goal) = goal {
                self.goal = Some(goal.kind);
                return Some(goal);
            }
        }
        None
    }
    pub(super) fn control(
        &mut self,
        ctx: &Context<'_>,
        profile: &config::Profile,
        goal: Option<DriveGoal>,
    ) -> Input {
        self.controller = None;
        let path_target = self.controllers.iter().find_map(|state| match state {
            ControlState::Drive(memory) => memory.target_for(ctx, goal),
            _ => None,
        });
        let recovery_goal = goal.map(|mut goal| {
            if let Some([x, z]) = path_target {
                goal.target[0] = x;
                goal.target[2] = z;
            }
            goal
        });
        for (config, state) in profile.controllers.iter().zip(&mut self.controllers) {
            match (config, state) {
                (Controller::Recover(config), ControlState::Recover(state)) => {
                    state.observe(ctx, config, recovery_goal);
                }
                (Controller::Stunts(_), ControlState::Stunts(state)) => state.observe(ctx),
                (Controller::Drive(config), ControlState::Drive(state)) => {
                    state.observe(ctx, config, goal);
                }
                _ => {}
            }
        }
        if !ctx.active() {
            return Input::NEUTRAL;
        }
        for (config, state) in profile.controllers.iter().zip(&mut self.controllers) {
            let (kind, input) = match (config, state) {
                (Controller::Recover(_), ControlState::Recover(state)) => {
                    (ControllerKind::Recovery, state.control(ctx, recovery_goal))
                }
                (Controller::Stunts(config), ControlState::Stunts(state)) => {
                    (ControllerKind::Stunts, state.control(ctx, config, goal))
                }
                (Controller::Drive(config), ControlState::Drive(state)) => (
                    ControllerKind::Driving,
                    goal.map(|goal| super::driving::control(ctx, config, state, goal)),
                ),
                _ => unreachable!("validated behavior layout"),
            };
            if let Some(input) = input {
                self.controller = Some(kind);
                return input;
            }
        }
        Input::NEUTRAL
    }
    pub(crate) fn compatible(&self, profile: &config::Profile) -> bool {
        self.goals.len() == profile.goals.len()
            && self.controllers.len() == profile.controllers.len()
            && self
                .goals
                .iter()
                .zip(&profile.goals)
                .all(|(state, config)| {
                    matches!(
                        (state, config),
                        (GoalState::Race(_), Goal::Race(_))
                            | (GoalState::Repair(_), Goal::Repair(_))
                            | (GoalState::Power(_), Goal::Power(_))
                            | (GoalState::Combat(_), Goal::Combat(_))
                            | (GoalState::Ambush(_), Goal::Ambush(_))
                    )
                })
            && self
                .controllers
                .iter()
                .zip(&profile.controllers)
                .all(|(state, config)| match (state, config) {
                    (ControlState::Drive(state), Controller::Drive(config)) => {
                        state.compatible(config)
                    }
                    (ControlState::Recover(_), Controller::Recover(_))
                    | (ControlState::Stunts(_), Controller::Stunts(_)) => true,
                    _ => false,
                })
    }
    pub(crate) fn digest(&self, d: &mut Digest) {
        d.u64(self.goals.len() as u64);
        for state in &self.goals {
            match state {
                GoalState::Race(s) => {
                    d.byte(0);
                    d.u64(s.route as u64);
                    d.u64(s.checkpoint as u64);
                    d.byte(s.lap);
                    d.flag(s.initialized);
                }
                GoalState::Repair(s) => {
                    d.byte(1);
                    s.digest(d);
                }
                GoalState::Power(s) => {
                    d.byte(4);
                    s.digest(d);
                }
                GoalState::Combat(s) => {
                    d.byte(2);
                    s.digest(d);
                }
                GoalState::Ambush(s) => {
                    d.byte(3);
                    s.digest(d);
                }
            }
        }
        d.u64(self.controllers.len() as u64);
        for state in &self.controllers {
            match state {
                ControlState::Recover(s) => {
                    d.byte(0);
                    s.digest(d);
                }
                ControlState::Stunts(s) => {
                    d.byte(1);
                    s.digest(d);
                }
                ControlState::Drive(state) => {
                    d.byte(2);
                    state.digest(d);
                }
            }
        }
        d.flag(self.goal.is_some());
        if let Some(goal) = self.goal {
            goal.digest(d);
        }
        d.byte(match self.controller {
            None => 0,
            Some(ControllerKind::Recovery) => 1,
            Some(ControllerKind::Stunts) => 2,
            Some(ControllerKind::Driving) => 3,
        });
    }
}
