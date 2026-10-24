//! Local presentation preference, driven by deliberate input rather than connection state.
use bevy::{
    input::{
        ButtonState, InputSystems,
        gamepad::GamepadEvent,
        keyboard::KeyboardInput,
        mouse::{MouseButtonInput, MouseMotion, MouseWheel},
    },
    prelude::*,
};
use std::collections::HashMap;

#[derive(Resource, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Prompts {
    #[default]
    Desktop,
    Controller,
}
impl Prompts {
    pub fn controller(self) -> bool {
        self == Self::Controller
    }
    pub fn select(self) -> &'static str {
        if self.controller() { "A" } else { "Enter" }
    }
    pub fn back(self) -> &'static str {
        if self.controller() { "B" } else { "Esc" }
    }
    pub fn previous(self) -> &'static str {
        if self.controller() { "LB" } else { "Left" }
    }
    pub fn next(self) -> &'static str {
        if self.controller() { "RB" } else { "Right" }
    }
    pub fn navigation(self, browse: bool, back: &str) -> String {
        let keys = if self.controller() {
            "D-pad / stick"
        } else if browse {
            "Up/Down"
        } else {
            "Arrows"
        };
        let prefix = if browse {
            format!("{}/{}: browse | ", self.previous(), self.next())
        } else {
            String::new()
        };
        format!(
            "{prefix}{keys}: choose | {}: select | {}: {back}",
            self.select(),
            self.back()
        )
    }
}
pub(super) fn install(app: &mut App) {
    app.init_resource::<Prompts>()
        .add_message::<KeyboardInput>()
        .add_message::<GamepadEvent>()
        .add_message::<MouseButtonInput>()
        .add_message::<MouseMotion>()
        .add_message::<MouseWheel>()
        .add_systems(PreUpdate, track.after(InputSystems));
}
fn track(
    mut prompts: ResMut<Prompts>,
    mut keys: MessageReader<KeyboardInput>,
    mut pads: MessageReader<GamepadEvent>,
    mouse: (
        MessageReader<MouseButtonInput>,
        MessageReader<MouseMotion>,
        MessageReader<MouseWheel>,
    ),
    gamepads: Query<&Gamepad>,
    mut axes: Local<HashMap<(Entity, GamepadAxis), f32>>,
) {
    let (mut buttons, mut motion, mut wheel) = mouse;
    let keyboard = keys
        .read()
        .any(|e| e.state == ButtonState::Pressed && !e.repeat);
    keys.clear();
    let click = buttons.read().any(|e| e.state == ButtonState::Pressed);
    buttons.clear();
    let movement: Vec2 = motion.read().map(|e| e.delta).sum();
    let scroll = wheel.read().any(|e| e.x != 0.0 || e.y != 0.0);
    wheel.clear();
    let mut controller = false;
    for event in pads.read() {
        match event {
            GamepadEvent::Button(e) => {
                controller |= e.state == ButtonState::Pressed
                    && gamepads
                        .get(e.entity)
                        .is_ok_and(|pad| pad.just_pressed(e.button));
            }
            GamepadEvent::Axis(e) => {
                let last = axes.entry((e.entity, e.axis)).or_default();
                if e.value.abs() < 0.25 {
                    *last = 0.0;
                } else if e.value.abs() >= 0.55 && (e.value - *last).abs() >= 0.15 {
                    *last = e.value;
                    controller = true;
                }
            }
            GamepadEvent::Connection(_) => {}
        }
    }
    axes.retain(|(entity, _), _| gamepads.contains(*entity));
    let next = if keyboard || click || scroll || movement.length_squared() >= 4.0 {
        Prompts::Desktop
    } else if controller {
        Prompts::Controller
    } else if gamepads.is_empty() {
        Prompts::Desktop
    } else {
        *prompts
    };
    prompts.set_if_neq(next);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::{
        gamepad::{GamepadAxisChangedEvent, RawGamepadButtonChangedEvent, RawGamepadEvent},
        keyboard::{Key, NativeKey},
        mouse::MouseButtonInput,
    };
    #[test]
    fn prompts_follow_deliberate_input_ignore_drift_and_recover_on_disconnect() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::input::InputPlugin));
        install(&mut app);
        let pad = app.world_mut().spawn(Gamepad::default()).id();
        app.update();
        assert!(
            !app.world().resource::<Prompts>().controller(),
            "connecting does not choose a device"
        );
        app.world_mut()
            .write_message(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(
                pad,
                GamepadButton::South,
                1.0,
            )));
        app.update();
        assert!(app.world().resource::<Prompts>().controller());
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::KeyQ,
            logical_key: Key::Unidentified(NativeKey::Unidentified),
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
        assert!(!app.world().resource::<Prompts>().controller());
        app.world_mut()
            .write_message(GamepadEvent::Axis(GamepadAxisChangedEvent::new(
                pad,
                GamepadAxis::LeftStickX,
                0.1,
            )));
        app.update();
        assert!(!app.world().resource::<Prompts>().controller());
        app.world_mut()
            .write_message(GamepadEvent::Axis(GamepadAxisChangedEvent::new(
                pad,
                GamepadAxis::LeftStickX,
                0.8,
            )));
        app.update();
        assert!(app.world().resource::<Prompts>().controller());
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Pressed,
            window: Entity::PLACEHOLDER,
        });
        app.update();
        assert!(!app.world().resource::<Prompts>().controller());
        app.world_mut()
            .write_message(GamepadEvent::Axis(GamepadAxisChangedEvent::new(
                pad,
                GamepadAxis::LeftStickX,
                0.81,
            )));
        app.update();
        assert!(
            !app.world().resource::<Prompts>().controller(),
            "held-stick noise must not steal keyboard/mouse prompts"
        );
        app.world_mut()
            .write_message(GamepadEvent::Axis(GamepadAxisChangedEvent::new(
                pad,
                GamepadAxis::LeftStickX,
                -0.8,
            )));
        app.update();
        assert!(app.world().resource::<Prompts>().controller());
        app.world_mut().despawn(pad);
        app.update();
        assert!(!app.world().resource::<Prompts>().controller());
    }
}
