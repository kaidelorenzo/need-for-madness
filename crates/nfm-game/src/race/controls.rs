//! Local race UI controls; opening details never pauses simulation or networking.
use super::{Race, RacePhase};
use crate::input::ControllerInput;
use bevy::prelude::*;
use std::time::Duration;

const QUIT_HOLD: Duration = Duration::from_millis(1250);

#[derive(Resource, Default)]
pub(crate) struct RaceUi {
    pub details: bool,
    held: Duration,
    quit_sent: bool,
}
impl RaceUi {
    pub fn quit_progress(&self) -> Option<f32> {
        // A normal close tap must not reopen the panel on the following frame.
        (self.held >= Duration::from_millis(250))
            .then(|| (self.held.as_secs_f32() / QUIT_HOLD.as_secs_f32()).min(1.0))
    }
}

pub(crate) fn update(
    keys: Res<ButtonInput<KeyCode>>,
    controller: Res<ControllerInput>,
    time: Res<Time<Real>>,
    race: Option<Res<Race>>,
    mut ui: ResMut<RaceUi>,
    mut phase: ResMut<NextState<RacePhase>>,
    mut exit: MessageWriter<AppExit>,
) {
    let pressed =
        keys.just_pressed(KeyCode::Escape) || controller.just_pressed(GamepadButton::East);
    let held = keys.pressed(KeyCode::Escape) || controller.pressed(GamepadButton::East);
    if race.is_none() {
        if pressed {
            phase.set(RacePhase::Menu);
        }
        return;
    }
    if pressed {
        ui.details = !ui.details;
        ui.held = Duration::ZERO;
        ui.quit_sent = false;
    } else if held {
        ui.held = ui.held.saturating_add(time.delta());
        if ui.held >= QUIT_HOLD && !ui.quit_sent {
            exit.write(AppExit::Success);
            ui.quit_sent = true;
        }
    } else {
        ui.held = Duration::ZERO;
        ui.quit_sent = false;
    }
    if ui.details
        && (keys.just_pressed(KeyCode::Backspace) || controller.just_pressed(GamepadButton::West))
    {
        phase.set(RacePhase::Menu);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::race::{Mode, StartSequence};
    use bevy::ecs::system::RunSystemOnce;
    use nfm_sim::{definition::RaceDefinition, race::Simulation, roster::PlayerCount};

    fn world() -> World {
        let definition = RaceDefinition::practice(PlayerCount::default());
        let simulation = Simulation::from_definition(&definition);
        let snapshot = simulation.snapshot();
        let mut world = World::new();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.init_resource::<ControllerInput>();
        world.init_resource::<Time<Real>>();
        world.init_resource::<RaceUi>();
        world.init_resource::<NextState<RacePhase>>();
        world.init_resource::<Messages<AppExit>>();
        world.insert_resource(Race {
            mode: Mode::Offline(Box::new(simulation)),
            previous: snapshot.clone(),
            current: snapshot,
            definition: definition.into(),
            error: None,
            start: StartSequence::Running,
        });
        world
    }

    fn step(world: &mut World, elapsed: Duration) {
        world.resource_mut::<Time<Real>>().advance_by(elapsed);
        world.run_system_once(update).unwrap();
        world.resource_mut::<ButtonInput<KeyCode>>().clear();
    }

    #[test]
    fn tap_toggles_details_while_a_continuous_hold_quits_once() {
        let mut world = world();
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        step(&mut world, Duration::ZERO);
        assert!(world.resource::<RaceUi>().details);
        assert!(matches!(
            world.resource::<NextState<RacePhase>>(),
            NextState::Unchanged
        ));
        assert!(world.resource::<Messages<AppExit>>().is_empty());
        step(
            &mut world,
            QUIT_HOLD.checked_sub(Duration::from_millis(1)).unwrap(),
        );
        assert!(world.resource::<Messages<AppExit>>().is_empty());
        step(&mut world, Duration::from_millis(1));
        assert_eq!(world.resource::<Messages<AppExit>>().len(), 1);
        step(&mut world, QUIT_HOLD);
        assert_eq!(world.resource::<Messages<AppExit>>().len(), 1);
    }

    #[test]
    fn releasing_cancels_the_quit_hold_and_details_offer_menu_navigation() {
        let mut world = world();
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        step(&mut world, Duration::ZERO);
        step(&mut world, QUIT_HOLD / 2);
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::Escape);
        step(&mut world, Duration::ZERO);
        assert!(world.resource::<RaceUi>().quit_progress().is_none());
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        step(&mut world, Duration::ZERO);
        assert!(!world.resource::<RaceUi>().details);
        step(&mut world, QUIT_HOLD / 2);
        assert!(world.resource::<Messages<AppExit>>().is_empty());
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::Escape);
        step(&mut world, Duration::ZERO);
        world.resource_mut::<RaceUi>().details = true;
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Backspace);
        step(&mut world, Duration::ZERO);
        assert!(matches!(
            world.resource::<NextState<RacePhase>>(),
            NextState::Pending(RacePhase::Menu)
        ));
        assert!(world.resource::<Messages<AppExit>>().is_empty());
    }
}
