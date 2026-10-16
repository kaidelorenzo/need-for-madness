//! Hardware sampling happens once per display frame, before fixed simulation ticks.
#![allow(clippy::needless_pass_by_value)]
use bevy::{input::InputSystems, prelude::*};
use nfm_sim::input::Input;
#[derive(Resource, Default)]
pub(super) struct LocalInput(pub Input);
pub(super) struct InputPlugin;
impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LocalInput>()
            .add_systems(PreUpdate, sample.after(InputSystems));
    }
}
fn sample(keys: Res<ButtonInput<KeyCode>>, mut local: ResMut<LocalInput>) {
    let mut bits = 0;
    for (pressed, bit) in [
        (
            keys.pressed(KeyCode::ArrowUp) || keys.pressed(KeyCode::KeyW),
            Input::UP,
        ),
        (
            keys.pressed(KeyCode::ArrowDown) || keys.pressed(KeyCode::KeyS),
            Input::DOWN,
        ),
        (
            keys.pressed(KeyCode::ArrowLeft) || keys.pressed(KeyCode::KeyA),
            Input::LEFT,
        ),
        (
            keys.pressed(KeyCode::ArrowRight) || keys.pressed(KeyCode::KeyD),
            Input::RIGHT,
        ),
        (keys.pressed(KeyCode::Space), Input::HANDBRAKE),
    ] {
        if pressed {
            bits |= bit;
        }
    }
    local.0 = Input::from_bits(bits).expect("known controls");
}
