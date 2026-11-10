//! Immutable checked commands, shared by rollback snapshots; observations can invalidate them.
use super::Context;
use crate::{digest::Digest, input::Input};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Command {
    pub input: Input,
    pub motion: u64,
    pub checkpoint: usize,
    pub lap: u8,
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Execution {
    commands: Arc<[Command]>,
    cursor: usize,
    fingerprint: u64,
}
impl std::fmt::Debug for Execution {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Execution")
            .field("commands", &self.commands.len())
            .field("cursor", &self.cursor)
            .field("fingerprint", &self.fingerprint)
            .finish()
    }
}
/// Read-only view of a checked flight. Identity is stable as commands are consumed;
/// changed motion or objectives may invalidate the plan before the next input.
#[derive(Clone, Copy, Debug)]
pub struct PlannedFlight<'a> {
    execution: &'a Execution,
}
impl PlannedFlight<'_> {
    #[must_use]
    pub fn id(&self) -> u64 {
        self.execution.fingerprint
    }
    pub fn inputs(&self) -> impl ExactSizeIterator<Item = Input> + '_ {
        self.execution.commands[self.execution.cursor..]
            .iter()
            .map(|command| command.input)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Rejection {
    Exhausted,
    MissingPrediction,
    Motion,
    Progress,
}
impl Rejection {
    pub fn reason(self) -> &'static str {
        match self {
            Self::Exhausted => "exhausted",
            Self::MissingPrediction => "missing_prediction",
            Self::Motion => "motion_changed",
            Self::Progress => "progress_changed",
        }
    }
}

impl Execution {
    pub fn new(commands: Vec<Command>) -> Option<Self> {
        if commands.is_empty() {
            return None;
        }
        let mut digest = Digest::new();
        digest.u64(commands.len() as u64);
        for command in &commands {
            digest.byte(command.input.bits());
            digest.u64(command.motion);
            digest.u64(command.checkpoint as u64);
            digest.byte(command.lap);
        }
        Some(Self {
            commands: commands.into(),
            cursor: 0,
            fingerprint: digest.finish(),
        })
    }
    pub fn view(&self) -> PlannedFlight<'_> {
        PlannedFlight { execution: self }
    }
    pub fn take(&mut self, ctx: &Context<'_>) -> Option<Input> {
        self.next(ctx).ok()
    }
    pub fn next(&mut self, ctx: &Context<'_>) -> Result<Input, Rejection> {
        let command = self.commands.get(self.cursor).ok_or(Rejection::Exhausted)?;
        let source = ctx.prediction.ok_or(Rejection::MissingPrediction)?;
        if command.motion != source.key() {
            return Err(Rejection::Motion);
        }
        if command.checkpoint != ctx.progress.next_checkpoint
            || command.lap != ctx.progress.completed_laps
        {
            return Err(Rejection::Progress);
        }
        self.cursor += 1;
        Ok(command.input)
    }
    /// Planning consumes its first input on a private copy. Put that input back
    /// before installation, and require the actual application pose to match.
    pub fn for_application(mut self, ctx: &Context<'_>) -> Option<Self> {
        self.cursor = self.cursor.checked_sub(1)?;
        let command = self.commands.get(self.cursor)?;
        (command.motion == ctx.prediction?.key()
            && command.checkpoint == ctx.progress.next_checkpoint
            && command.lap == ctx.progress.completed_laps)
            .then_some(self)
    }
    pub fn digest(&self, digest: &mut Digest) {
        digest.u64(self.fingerprint);
        digest.u64(self.cursor as u64);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ai::perception::TrackIndex,
        car::CarDefinition,
        definition::RaceDefinition,
        forecast::MotionSource,
        race::{PlayerId, Simulation, Track},
    };

    #[test]
    fn checked_commands_replay_and_reject_displacement_before_the_next_input() {
        for hz in [21, 120] {
            let definition =
                RaceDefinition::new(Track::default(), vec![CarDefinition::tornado()], 7)
                    .unwrap()
                    .with_tick_hz(hz)
                    .unwrap();
            let mut sim = Simulation::from_definition(&definition);
            sim.step([Input::NEUTRAL]);
            let state = sim.snapshot();
            let observations = sim.ai_observations().to_vec();
            let index = TrackIndex::new(definition.track());
            let car = &state.cars[0];
            let source = MotionSource {
                body: &car.body,
                dynamics: &car.physics,
                integration: &car.integration,
                random: &state.random,
                timing: sim.motion_timing(),
            };
            let ctx = Context {
                planning_lead: 0,
                prediction: Some(source),
                progress: &car.progress,
                track: definition.track(),
                cars: &observations,
                me: &observations[0],
                hz,
                index: &index,
                race: &state.race,
            };
            let control = Input::from_bits(Input::UP | Input::LEFT).unwrap();
            let mut forecast = sim.forecast(PlayerId(0)).unwrap();
            forecast.step(control);
            let command = Command {
                input: control,
                motion: source.key(),
                checkpoint: car.progress.next_checkpoint,
                lap: car.progress.completed_laps,
            };
            let mut execution = Execution::new(vec![
                command,
                Command {
                    motion: forecast.source().key(),
                    ..command
                },
            ])
            .unwrap();
            assert_eq!(execution.take(&ctx), Some(control));
            let mut displaced = execution.clone();
            sim.step([control]);
            let next = sim.snapshot();
            let car = &next.cars[0];
            let source = MotionSource {
                body: &car.body,
                dynamics: &car.physics,
                integration: &car.integration,
                random: &next.random,
                timing: sim.motion_timing(),
            };
            let ctx = Context {
                prediction: Some(source),
                progress: &car.progress,
                ..ctx
            };
            assert_eq!(execution.take(&ctx), Some(control));
            assert_eq!(
                execution.take(&ctx),
                None,
                "completed command buffer must not repeat"
            );
            let mut knocked = car.body.clone();
            knocked.x += 100.0;
            let ctx = Context {
                prediction: Some(MotionSource {
                    body: &knocked,
                    ..source
                }),
                ..ctx
            };
            assert_eq!(
                displaced.take(&ctx),
                None,
                "a collision must invalidate controls before replay"
            );
            assert_eq!(
                displaced.cursor, 1,
                "failed validation must not consume a command"
            );
        }
    }
}
