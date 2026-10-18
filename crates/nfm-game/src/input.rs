//! Hardware sampling happens once per display frame, before fixed simulation ticks.
#![allow(clippy::needless_pass_by_value)]
use bevy::{input::InputSystems, prelude::*};
use nfm_sim::input::Input;
#[derive(Resource, Default)]
pub(super) struct LocalInput(pub Input);
#[derive(Resource, Default)]
pub(super) struct RestartRequest(pub Option<u32>);
pub(super) struct InputPlugin;
impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RestartRequest>()
            .add_systems(
                PreUpdate,
                request_restart
                    .after(crate::race::RaceSystems::Network)
                    .run_if(resource_exists::<crate::race::Race>),
            )
            .init_resource::<LocalInput>()
            .add_systems(
                PreUpdate,
                (sample.run_if(driving), clear.run_if(not(driving)))
                    .after(InputSystems)
                    .after(crate::race::RaceSystems::Network),
            );
    }
}
fn request_restart(
    keys: Res<ButtonInput<KeyCode>>,
    race: Res<crate::race::Race>,
    mut request: ResMut<RestartRequest>,
) {
    let round = race.current.race.restart.round;
    if request.0.is_some_and(|requested| requested != round) {
        request.0 = None;
    }
    if race.error.is_none() && race.mode.ready() && keys.just_pressed(KeyCode::KeyR) {
        request.0 = Some(round);
    }
}
fn driving(race: Option<Res<crate::race::Race>>) -> bool {
    race.is_some_and(|race| race.error.is_none() && !race.is_finished())
}
fn clear(mut local: ResMut<LocalInput>) {
    local.0 = Input::NEUTRAL;
}
fn sample(keys: Res<ButtonInput<KeyCode>>, mut local: ResMut<LocalInput>) {
    local.0 = sampled_input(&keys);
}

fn sampled_input(keys: &ButtonInput<KeyCode>) -> Input {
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
    Input::from_bits(bits).expect("known controls")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_driving_keys_are_cleared_and_ignored_after_the_race_ends() {
        use crate::race::{Mode, Race, StartSequence};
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
                mode: Mode::Offline(Box::new(simulation)),
                previous: snapshot.clone(),
                current: snapshot,
                error: None,
                definition,
                start: StartSequence::Running,
            })
            .add_plugins(InputPlugin);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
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
