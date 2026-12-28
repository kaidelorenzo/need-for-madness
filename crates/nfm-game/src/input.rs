//! Hardware sampling happens once per display frame, before fixed simulation ticks.
#![allow(clippy::needless_pass_by_value)]
use bevy::{input::InputSystems, prelude::*};
use nfm_sim::input::Input;
mod prompts;
pub(crate) use prompts::{
    Action as PromptAction, FixedInputIconText, InputIconFonts, InputIconText, PromptFonts, Prompts,
};

pub(crate) fn tab_just_pressed(keys: &ButtonInput<KeyCode>) -> bool {
    keys.just_pressed(KeyCode::Tab) && !keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight])
}

/// Merged native gamepad state for the one local player. No synthetic keyboard
/// events: keyboard and gamepad actions meet at the existing input boundary.
#[derive(Resource, Default)]
pub(super) struct ControllerInput {
    buttons: ButtonInput<GamepadButton>,
    pub navigation: Vec2,
}
impl ControllerInput {
    pub fn pressed(&self, button: GamepadButton) -> bool {
        self.buttons.pressed(button)
    }
    pub fn just_pressed(&self, button: GamepadButton) -> bool {
        self.buttons.just_pressed(button)
    }
    pub fn pressed_action(&self, action: PromptAction) -> bool {
        action.buttons().iter().all(|button| self.pressed(*button))
    }
    pub fn just_pressed_action(&self, action: PromptAction) -> bool {
        let buttons = action.buttons();
        buttons.iter().any(|button| self.just_pressed(*button))
            && (buttons.len() == 1 || self.pressed_action(action))
    }
}
fn read_controllers(gamepads: Query<&Gamepad>, mut controller: ResMut<ControllerInput>) {
    controller.navigation = gamepads
        .iter()
        .map(Gamepad::left_stick)
        .find(|v| v.length_squared() > 0.25)
        .unwrap_or(Vec2::ZERO);
    controller.buttons.clear();
    for button in GamepadButton::all() {
        let held = gamepads.iter().any(|pad| pad.pressed(button));
        let tapped = gamepads.iter().any(|pad| pad.just_pressed(button));
        if held || tapped {
            controller.buttons.press(button);
        }
        if !held {
            controller.buttons.release(button);
        }
    }
}
#[derive(Resource, Default)]
pub(super) struct LocalInput(pub Input);
#[derive(Resource, Default)]
pub(super) struct RestartRequest(pub Option<u32>);
pub(super) struct InputPlugin;
impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        prompts::install(app);
        app.init_resource::<ControllerInput>()
            .init_resource::<crate::race::RaceUi>()
            .add_systems(
                PreUpdate,
                read_controllers
                    .after(InputSystems)
                    .before(crate::race::RaceSystems::Controls),
            )
            .init_resource::<RestartRequest>()
            .add_systems(
                PreUpdate,
                request_restart
                    .after(crate::race::RaceSystems::Network)
                    .after(read_controllers)
                    .after(crate::race::RaceSystems::Controls)
                    .run_if(resource_exists::<crate::race::Race>),
            )
            .init_resource::<LocalInput>()
            .add_systems(
                PreUpdate,
                (sample.run_if(driving), clear.run_if(not(driving)))
                    .after(InputSystems)
                    .after(read_controllers)
                    .after(crate::race::RaceSystems::Network)
                    .after(crate::race::RaceSystems::Controls),
            );
    }
}
fn request_restart(
    keys: Res<ButtonInput<KeyCode>>,
    controller: Res<ControllerInput>,
    ui: Res<crate::race::RaceUi>,
    race: Res<crate::race::Race>,
    mut request: ResMut<RestartRequest>,
) {
    let round = race.current.race.restart.round;
    if request.0.is_some_and(|requested| requested != round) {
        request.0 = None;
    }
    if race.error.is_none()
        && race.mode.ready()
        && !ui.is_open()
        && !race.is_spectator()
        && (keys.just_pressed(KeyCode::KeyR)
            || controller.just_pressed_action(crate::input::PromptAction::Restart))
    {
        request.0 = Some(round);
    }
}
fn driving(race: Option<Res<crate::race::Race>>, ui: Res<crate::race::RaceUi>) -> bool {
    !ui.is_open() && race.is_some_and(|race| race.error.is_none() && !race.is_finished())
}
fn clear(mut local: ResMut<LocalInput>) {
    local.0 = Input::NEUTRAL;
}
fn sample(
    keys: Res<ButtonInput<KeyCode>>,
    controller: Res<ControllerInput>,
    race: Option<Res<crate::race::Race>>,
    mut local: ResMut<LocalInput>,
) {
    // Match active airborne controls, including entry on this sampled input.
    // Ground handbraking retains the normal acceleration/braking buttons.
    let tricking = race.as_ref().is_some_and(|race| {
        race.mode.player().is_some_and(|player| {
            let physics = &race.current.cars[player].physics;
            !physics.mtouch
                && !physics.wtouch
                && (matches!(physics.loop_state, -1 | 1 | 2)
                    || (physics.loop_state == 0
                        && !physics.pushed
                        && controller.pressed_action(crate::input::PromptAction::Trick)))
        })
    });
    let (up, down) = if tricking {
        (PromptAction::TrickUp, PromptAction::TrickDown)
    } else {
        (PromptAction::Accelerate, PromptAction::Brake)
    };
    let mut bits = sampled_input(&keys).bits();
    for (action, bit) in [
        (PromptAction::Left, Input::LEFT),
        (PromptAction::Right, Input::RIGHT),
        (up, Input::UP),
        (down, Input::DOWN),
        (PromptAction::Trick, Input::HANDBRAKE),
    ] {
        if controller.pressed_action(action) {
            bits |= bit;
        }
    }
    if tricking && controller.pressed_action(PromptAction::Fly) {
        bits |= Input::UP | Input::DOWN;
    }
    local.0 = Input::from_bits(bits).expect("known controls");
}

fn sampled_input(keys: &ButtonInput<KeyCode>) -> Input {
    let mut bits = 0;
    for (action, bit) in [
        (PromptAction::Accelerate, Input::UP),
        (PromptAction::Brake, Input::DOWN),
        (PromptAction::Left, Input::LEFT),
        (PromptAction::Right, Input::RIGHT),
        (PromptAction::Trick, Input::HANDBRAKE),
    ] {
        if action.keys().iter().any(|key| keys.pressed(*key)) {
            bits |= bit;
        }
    }
    Input::from_bits(bits).expect("known controls")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_driving_keys_are_cleared_and_ignored_after_the_race_ends() {
        use crate::race::{Mode, Race, RaceUi, StartSequence};
        use bevy::ecs::system::RunSystemOnce;
        use nfm_sim::{
            definition::RaceDefinition,
            race::{Outcome, PlayerId, Simulation, Victory},
            roster::PlayerCount,
        };
        let definition = std::sync::Arc::new(RaceDefinition::practice(PlayerCount::default()));
        let simulation = Simulation::from_definition(&definition);
        let snapshot = simulation.snapshot();
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(Race {
                mode: Mode::offline(simulation),
                previous: snapshot.clone(),
                current: snapshot,
                error: None,
                definition,
                start: StartSequence::Running,
            })
            .add_plugins(InputPlugin);
        app.init_resource::<Time<Virtual>>()
            .init_resource::<NextState<crate::race::RacePhase>>()
            .add_message::<crate::race::PauseAction>();
        app.world_mut()
            .resource_mut::<ControllerInput>()
            .buttons
            .press(GamepadButton::East);
        app.world_mut()
            .run_system_once(crate::race::handle_controls)
            .unwrap();
        assert!(
            !app.world().resource::<RaceUi>().is_open(),
            "braking must not open the pause menu"
        );
        app.world_mut()
            .resource_mut::<ControllerInput>()
            .buttons
            .reset_all();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
        app.update();
        assert!(app.world().resource::<LocalInput>().0.pressed(Input::UP));
        app.world_mut().resource_mut::<RaceUi>().page = crate::race::PausePage::Menu;
        app.update();
        assert_eq!(app.world().resource::<LocalInput>().0, Input::NEUTRAL);
        app.world_mut().resource_mut::<RaceUi>().page = crate::race::PausePage::Closed;
        app.update();
        assert!(app.world().resource::<LocalInput>().0.pressed(Input::UP));
        app.world_mut().resource_mut::<Race>().current.race.outcome = Outcome::Won {
            player: PlayerId(0),
            by: Victory::Race,
        };
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Space);
        app.update();
        assert_eq!(app.world().resource::<LocalInput>().0, Input::NEUTRAL);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyR);
        app.update();
        assert_eq!(app.world().resource::<RestartRequest>().0, Some(0));
        assert_eq!(app.world().resource::<LocalInput>().0, Input::NEUTRAL);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.world_mut()
            .resource_mut::<Race>()
            .current
            .race
            .restart
            .round = 1;
        app.update();
        assert_eq!(app.world().resource::<RestartRequest>().0, None);
        app.update();
        assert_eq!(app.world().resource::<LocalInput>().0, Input::NEUTRAL);
    }

    fn controller_app() -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins(bevy::input::InputPlugin)
            .init_resource::<ControllerInput>()
            .init_resource::<LocalInput>()
            .add_systems(
                PreUpdate,
                (read_controllers.after(InputSystems), sample).chain(),
            );
        let pad = app.world_mut().spawn(Gamepad::default()).id();
        (app, pad)
    }

    #[test]
    fn native_gamepad_events_merge_with_keys_and_release_on_disconnect() {
        use bevy::{
            ecs::system::RunSystemOnce,
            input::gamepad::{RawGamepadButtonChangedEvent, RawGamepadEvent},
        };
        let (mut app, pad) = controller_app();
        for (button, expected) in [
            (GamepadButton::DPadLeft, Input::LEFT),
            (GamepadButton::DPadRight, Input::RIGHT),
            (GamepadButton::DPadDown, 0),
            (GamepadButton::DPadUp, 0),
            (GamepadButton::RightTrigger2, 0),
            (GamepadButton::LeftTrigger2, 0),
            (GamepadButton::South, Input::UP),
            (GamepadButton::East, Input::DOWN),
            (GamepadButton::RightTrigger, Input::HANDBRAKE),
        ] {
            app.world_mut().write_message(RawGamepadEvent::Button(
                RawGamepadButtonChangedEvent::new(pad, button, 1.0),
            ));
            app.update();
            assert_eq!(app.world().resource::<LocalInput>().0.bits(), expected);
            assert!(
                app.world()
                    .resource::<ControllerInput>()
                    .just_pressed(button)
            );
            app.update();
            assert!(
                !app.world()
                    .resource::<ControllerInput>()
                    .just_pressed(button)
            );
            app.world_mut().write_message(RawGamepadEvent::Button(
                RawGamepadButtonChangedEvent::new(pad, button, 0.0),
            ));
            app.update();
            assert_eq!(app.world().resource::<LocalInput>().0, Input::NEUTRAL);
        }
        for value in [1.0, 0.0] {
            app.world_mut().write_message(RawGamepadEvent::Button(
                RawGamepadButtonChangedEvent::new(pad, GamepadButton::West, value),
            ));
        }
        app.update();
        assert!(
            app.world()
                .resource::<ControllerInput>()
                .just_pressed_action(PromptAction::Navigation)
        );
        assert!(
            !app.world()
                .resource::<ControllerInput>()
                .pressed_action(PromptAction::Navigation)
        );
        for button in [
            GamepadButton::DPadRight,
            GamepadButton::South,
            GamepadButton::East,
            GamepadButton::RightTrigger,
        ] {
            app.world_mut().write_message(RawGamepadEvent::Button(
                RawGamepadButtonChangedEvent::new(pad, button, 1.0),
            ));
        }
        app.update();
        assert_eq!(
            app.world().resource::<LocalInput>().0.bits(),
            Input::RIGHT | Input::UP | Input::DOWN | Input::HANDBRAKE
        );
        for button in [
            GamepadButton::DPadRight,
            GamepadButton::South,
            GamepadButton::East,
            GamepadButton::RightTrigger,
        ] {
            app.world_mut().write_message(RawGamepadEvent::Button(
                RawGamepadButtonChangedEvent::new(pad, button, 0.0),
            ));
        }
        app.update();
        app.world_mut()
            .get_mut::<Gamepad>(pad)
            .unwrap()
            .digital_mut()
            .press(GamepadButton::South);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ArrowLeft);
        // Sampling preserves held keyboard input alongside the controller.
        app.world_mut().run_system_once(sample).unwrap();
        let bits = app.world().resource::<LocalInput>().0.bits();
        assert_eq!(bits, Input::LEFT | Input::UP);
        app.world_mut().entity_mut(pad).despawn();
        app.update();
        assert!(
            !app.world()
                .resource::<ControllerInput>()
                .pressed(GamepadButton::South)
        );
        assert!(!app.world().resource::<LocalInput>().0.pressed(Input::UP));
    }

    #[test]
    fn controller_switches_pitch_buttons_on_trick_entry_and_landing() {
        use GamepadButton::{DPadDown, DPadUp, East, South};
        use bevy::input::gamepad::{RawGamepadButtonChangedEvent, RawGamepadEvent};
        let (mut app, pad) = controller_app();
        let definition = std::sync::Arc::new(nfm_sim::definition::RaceDefinition::practice(
            nfm_sim::roster::PlayerCount::default(),
        ));
        let simulation = nfm_sim::race::Simulation::from_definition(&definition);
        let snapshot = simulation.snapshot();
        app.insert_resource(crate::race::Race {
            mode: crate::race::Mode::offline(simulation),
            previous: snapshot.clone(),
            current: snapshot,
            definition,
            error: None,
            start: crate::race::StartSequence::Running,
        });
        for (grounded, state, pushed, bumper, face, pitch, expected) in [
            (true, 0, false, false, South, Some(DPadDown), Input::UP),
            (
                true,
                0,
                false,
                true,
                South,
                Some(DPadDown),
                Input::UP | Input::HANDBRAKE,
            ),
            (false, 0, false, false, East, Some(DPadUp), Input::DOWN),
            (
                false,
                0,
                true,
                true,
                South,
                Some(DPadDown),
                Input::UP | Input::HANDBRAKE,
            ),
            (
                false,
                0,
                false,
                true,
                South,
                Some(DPadDown),
                Input::DOWN | Input::HANDBRAKE,
            ),
            (false, 2, false, false, South, Some(DPadDown), Input::DOWN),
            (false, 2, false, false, East, Some(DPadUp), Input::UP),
            (false, -1, false, false, South, Some(DPadDown), Input::DOWN),
            (false, -1, false, false, East, Some(DPadUp), Input::UP),
            (false, 2, false, false, South, None, 0),
            (true, 2, false, false, South, Some(DPadDown), Input::UP),
        ] {
            {
                let mut race = app.world_mut().resource_mut::<crate::race::Race>();
                let physics = &mut race.current.cars[0].physics;
                physics.mtouch = grounded;
                physics.wtouch = grounded;
                physics.loop_state = state;
                physics.pushed = pushed;
            }
            for button in [South, East, DPadUp, DPadDown, GamepadButton::RightTrigger] {
                let pressed = button == face
                    || Some(button) == pitch
                    || (button == GamepadButton::RightTrigger && bumper);
                app.world_mut().write_message(RawGamepadEvent::Button(
                    RawGamepadButtonChangedEvent::new(pad, button, f32::from(pressed)),
                ));
            }
            app.update();
            assert_eq!(
                app.world().resource::<LocalInput>().0.bits(),
                expected,
                "grounded={grounded}, state={state}, pushed={pushed}, bumper={bumper}"
            );
        }
        {
            let mut race = app.world_mut().resource_mut::<crate::race::Race>();
            let physics = &mut race.current.cars[0].physics;
            physics.mtouch = false;
            physics.wtouch = false;
            physics.loop_state = 2;
        }
        for (south, east, expected) in [
            (true, true, Input::UP | Input::DOWN),
            (true, false, 0),
            (false, true, 0),
            (false, false, 0),
        ] {
            for (button, pressed) in [(South, south), (East, east), (DPadDown, false)] {
                app.world_mut().write_message(RawGamepadEvent::Button(
                    RawGamepadButtonChangedEvent::new(pad, button, f32::from(pressed)),
                ));
            }
            app.update();
            assert_eq!(app.world().resource::<LocalInput>().0.bits(), expected);
        }
    }

    #[test]
    fn horizontal_keys_match_the_presented_steering_direction() {
        for (key, expected) in [
            (KeyCode::ArrowLeft, Input::LEFT),
            (KeyCode::KeyA, Input::LEFT),
            (KeyCode::ArrowRight, Input::RIGHT),
            (KeyCode::KeyD, Input::RIGHT),
        ] {
            let mut keys = ButtonInput::default();
            keys.press(key);
            assert!(sampled_input(&keys).pressed(expected));
        }
    }
}
