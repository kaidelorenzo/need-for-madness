//! Essential race progress stays visible; controls and diagnostics are opt-in.
use super::{AuxiliaryHud, CameraSettings, RaceHud, RacePresentation, network};
use crate::race::{Mode, Race, RaceUi};
use bevy::{ecs::system::SystemParam, prelude::*};
use nfm_sim::race::Track;
use std::fmt::Write as _;

#[derive(Component)]
pub(super) struct Details;

pub(super) fn spawn(commands: &mut Commands) {
    commands.spawn((
        Details,
        AuxiliaryHud,
        RacePresentation,
        Text::new(""),
        TextFont {
            font_size: bevy::text::FontSize::Px(18.0),
            ..default()
        },
        TextColor(Color::WHITE),
        BackgroundColor(Color::srgba(0.02, 0.025, 0.04, 0.92)),
        Visibility::Hidden,
        // Details and menu-return feedback remain usable over the end-of-race panel.
        GlobalZIndex(30),
        Node {
            position_type: PositionType::Absolute,
            top: px(65),
            left: px(22),
            right: px(22),
            padding: UiRect::all(px(14)),
            ..default()
        },
    ));
}

/// Local presentation preferences never enter race snapshots.
#[derive(SystemParam)]
pub(super) struct Settings<'w> {
    network: Res<'w, network::DisplayOptions>,
    camera: Res<'w, CameraSettings>,
    controller: Res<'w, crate::input::ControllerInput>,
    ui: Res<'w, RaceUi>,
}
type DetailsFilter = (With<Details>, Without<RaceHud>);

pub(super) fn update(
    race: Res<Race>,
    track: Res<Track>,
    restart: Res<crate::input::RestartRequest>,
    settings: Settings,
    mut progress: Query<&mut Text, With<RaceHud>>,
    mut details: Query<(&mut Text, &mut Visibility), DetailsFilter>,
) {
    let Settings {
        network,
        camera,
        controller,
        ui,
    } = settings;
    let player = race.mode.player().unwrap_or(0);
    let viewed = race.viewed_player(camera.spectated_player);
    let car = &race.current.cars[viewed];
    let rank = race
        .current
        .race
        .standings
        .iter()
        .position(|id| *id == car.id)
        .map_or(1, |n| n + 1);
    for mut text in &mut progress {
        text.set_if_neq(Text::new(format!(
            "POSITION {rank} / {}    LAP {} / {}",
            race.current.cars.len(),
            (car.progress.completed_laps + 1).min(track.laps),
            track.laps,
        )));
    }
    for (mut text, mut visibility) in &mut details {
        // Keep menu-return feedback visible even when a second press closes details.
        let visible = ui.details || ui.menu_progress().is_some();
        visibility.set_if_neq(if visible {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if !visible {
            continue;
        }
        let mut status = if let Some(error) = &race.error {
            format!("Connection stopped: {error}")
        } else if !matches!(race.mode, Mode::Offline(_)) {
            if race.mode.ready() {
                race.definition
                    .label(race.current.cars[player].id)
                    .to_owned()
            } else {
                "Waiting for all drivers...".into()
            }
        } else {
            "Local race".into()
        };
        if let Some(diagnostics) = race.mode.diagnostics() {
            status.push('\n');
            status.push_str(&network::status(&diagnostics, network.details));
        }
        if viewed != player {
            let _ = write!(status, "\nSpectating: {}", race.definition.label(car.id));
        }
        let result = race.official_snapshot().unwrap_or(&race.current);
        let votes = result.race.restart.votes.len();
        if votes > 0 || restart.0 == Some(race.current.race.restart.round) {
            let _ = write!(
                status,
                "\nRestart: {votes}/{} agreed{}",
                race.definition.humans().get(),
                if restart.0.is_some() {
                    " - requested"
                } else {
                    " - press R to agree"
                }
            );
        }
        let selection = if race.local_wasted() {
            "Next car (cycles back to yours)"
        } else {
            "Navigation: route / nearest car / off"
        };
        let controls = if controller.connected {
            format!(
                "D-pad | Steer    RT/LT | Accelerate / brake\nBottom | Handbrake / tricks    Top | Camera: {}\nView/Select | {selection}    Menu/Start | Restart\nLB/RB (hold) | Look left/right    Stick clicks | Music/effects mute\nRight face button / Esc | Details (hold for main menu)",
                camera.label()
            )
        } else {
            format!(
                "WASD / arrows | Drive    Space | Handbrake / tricks\nV | Camera: {}    Z / X (hold) | Look left / right\nTab | {selection}\nM / N | Music / effects mute    F11 | Fullscreen\nR | Restart (all players agree)    F3 | Network details\nEsc | Close details (hold for main menu)",
                camera.label()
            )
        };
        let menu_key = if controller.connected {
            "Left face button / Backspace"
        } else {
            "Backspace"
        };
        let returning = ui.menu_progress().map_or_else(String::new, |progress| {
            format!("\nReturning to main menu: {:.0}%", progress * 100.0)
        });
        text.set_if_neq(Text::new(format!(
            "{}\nSpeed {:.0}    Checkpoint {} / {}\n{status}\n\n{controls}\n{menu_key} | Main menu    Race continues while details are open{returning}",
            track.name, car.physics.speed.abs(),
            car.progress.next_checkpoint + 1, track.checkpoints.len(),
        )));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use nfm_sim::{definition::RaceDefinition, race::Simulation, roster::PlayerCount};

    #[test]
    fn race_progress_stays_visible_and_details_are_opt_in() {
        let definition = RaceDefinition::practice(PlayerCount::new(1).unwrap());
        let simulation = Simulation::from_definition(&definition);
        let snapshot = simulation.snapshot();
        let mut world = World::new();
        world.insert_resource(definition.track().clone());
        world.insert_resource(Race {
            mode: Mode::Offline(Box::new(simulation)),
            previous: snapshot.clone(),
            current: snapshot,
            definition: definition.into(),
            error: None,
            start: crate::race::StartSequence::Running,
        });
        world.init_resource::<crate::input::RestartRequest>();
        world.init_resource::<network::DisplayOptions>();
        world.init_resource::<CameraSettings>();
        world.init_resource::<crate::input::ControllerInput>();
        world.init_resource::<RaceUi>();
        let progress = world.spawn((RaceHud, Text::new(""))).id();
        world
            .run_system_once(|mut commands: Commands| spawn(&mut commands))
            .unwrap();
        world.run_system_once(update).unwrap();
        let text = &world.get::<Text>(progress).unwrap().0;
        assert!(text.contains("POSITION 1 / 1    LAP 1 /"));
        assert!(!text.contains("Speed") && !text.contains("Drive"));
        let panel = world
            .query_filtered::<Entity, With<Details>>()
            .single(&world)
            .unwrap();
        assert_eq!(*world.get::<Visibility>(panel).unwrap(), Visibility::Hidden);
        world.resource_mut::<RaceUi>().details = true;
        world.run_system_once(update).unwrap();
        assert_eq!(
            *world.get::<Visibility>(panel).unwrap(),
            Visibility::Inherited
        );
        let text = &world.get::<Text>(panel).unwrap().0;
        assert!(text.contains("Speed") && text.contains("WASD"));
        assert!(text.contains("Backspace | Main menu"));
        world.resource_mut::<RaceUi>().details = false;
        world.run_system_once(update).unwrap();
        assert_eq!(*world.get::<Visibility>(panel).unwrap(), Visibility::Hidden);
    }
}
