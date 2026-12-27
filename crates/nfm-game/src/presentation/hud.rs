//! Essential race progress stays visible; controls and diagnostics are opt-in.
use super::{AuxiliaryHud, CameraSettings, RaceHud, network};
use crate::race::{Mode, Race};
use bevy::{ecs::system::SystemParam, prelude::*};
use nfm_sim::race::Track;
use std::fmt::Write as _;

#[derive(Component)]
pub(super) struct Details;

#[derive(Component)]
pub(super) struct Wasted;

pub(super) fn spawn(commands: &mut ChildSpawnerCommands) {
    // Race counters own the top row; secondary information is placed below.
    commands
        .spawn((Node {
            position_type: PositionType::Absolute,
            top: px(12),
            left: px(22),
            right: px(22),
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Start,
            column_gap: px(24),
            ..default()
        },))
        .with_children(|row| {
            row.spawn((RaceHud, counter_label()));
            row.spawn((Wasted, counter_label()));
        });
    commands.spawn((
        Details,
        AuxiliaryHud,
        Text::new(""),
        TextFont {
            font_size: bevy::text::FontSize::Px(18.0),
            ..default()
        },
        crate::menu::theme::text(Color::WHITE),
        crate::menu::theme::panel(Color::srgba(0.02, 0.025, 0.04, 0.92)),
        Visibility::Hidden,
        // Diagnostics remain usable over the end-of-race panel.
        GlobalZIndex(30),
        Node {
            position_type: PositionType::Absolute,
            top: px(132),
            left: px(22),
            right: px(22),
            padding: UiRect::all(px(14)),
            ..default()
        },
    ));
}

fn counter_label() -> impl Bundle {
    (
        Text::default(),
        TextFont::from_font_size(super::startup::glyphs::COUNTER_SIZE),
        super::startup::glyphs::HINTING,
        TextColor(Color::WHITE),
        Node {
            flex_shrink: 0.0,
            ..default()
        },
    )
}

/// Local presentation preferences never enter race snapshots.
#[derive(SystemParam)]
pub(super) struct Settings<'w> {
    network: Res<'w, network::DisplayOptions>,
    prompts: Res<'w, crate::input::Prompts>,
    camera: Res<'w, CameraSettings>,
    navigation: Res<'w, super::NavigationSettings>,
    roster: Option<Res<'w, crate::race::RaceSettings>>,
}
type DetailsFilter = (With<Details>, Without<RaceHud>);
type WastedFilter = (With<Wasted>, Without<Details>, Without<RaceHud>);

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
        prompts,
        camera,
        navigation,
        roster,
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
        let spectating = if race.is_spectator() {
            format!(
                "\nSPECTATING {} · {}: next car",
                race.definition.label(car.id),
                prompts.action(crate::input::PromptAction::Navigation)
            )
        } else {
            String::new()
        };
        text.set_if_neq(Text::new(format!(
            "POSITION {rank} / {}    LAP {} / {}{spectating}",
            race.current.cars.len(),
            (car.progress.completed_laps + 1).min(track.laps),
            track.laps,
        )));
    }
    for (mut text, mut visibility) in &mut details {
        let visible = network.details;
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
        append_navigation(&mut status, &navigation, &race, roster.as_deref());
        if let Some(diagnostics) = race.mode.diagnostics() {
            status.push('\n');
            status.push_str(&network::status(&diagnostics, network.details));
        }
        if viewed != player {
            let _ = write!(status, "\nSpectating: {}", race.definition.label(car.id));
        }
        let result = race.official_snapshot().unwrap_or(&race.current);
        let votes = result.race.restart.votes.len();
        if matches!(race.mode, crate::race::Mode::Network(_))
            && (votes > 0 || restart.0 == Some(race.current.race.restart.round))
        {
            let _ = write!(
                status,
                "\nRestart: {votes}/{} agreed{}",
                race.definition.humans().get(),
                if restart.0.is_some() {
                    " - requested".to_owned()
                } else {
                    format!(
                        " - press {} to agree",
                        prompts.action(crate::input::PromptAction::Restart)
                    )
                }
            );
        }
        text.set_if_neq(Text::new(format!(
            "{}\nSpeed {:.0}    Checkpoint {} / {}\n{status}\n\n{} | Hide race and network details",
            track.name,
            car.physics.speed.abs(),
            car.progress.next_checkpoint + 1,
            track.checkpoints.len(),
            prompts.action(crate::input::PromptAction::Details),
        )));
    }
}

pub(super) fn update_wasted(
    race: Res<Race>,
    mut wasted: Query<(&mut Text, &mut Visibility), WastedFilter>,
) {
    let player = race.mode.player().unwrap_or(0);
    // Match Java's opponent count; spectators have no car to exclude. Use
    // confirmed destruction state so rollback predictions cannot flash a waste.
    let exclude = (!race.is_spectator()).then_some(player);
    let opponents = race.current.cars.len() - usize::from(exclude.is_some());
    let destroyed = race.official_snapshot().map_or(0, |snapshot| {
        snapshot
            .cars
            .iter()
            .filter(|car| Some(usize::from(car.id.0)) != exclude && car.physics.is_destroyed())
            .count()
    });
    for (mut text, mut visibility) in &mut wasted {
        text.set_if_neq(Text::new(format!("WASTED {destroyed} / {opponents}")));
        visibility.set_if_neq(if opponents == 0 {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
}

fn append_navigation(
    status: &mut String,
    navigation: &super::NavigationSettings,
    race: &Race,
    roster: Option<&crate::race::RaceSettings>,
) {
    if let Some(point) = navigation.race_point() {
        let kind = if point.checkpoint {
            "checkpoint"
        } else {
            "route point"
        };
        let _ = write!(
            status,
            "\nRace guidance target: {kind}\nMeters to race point: {:.0}",
            point.meters
        );
    }
    if let Some(opponent) = navigation.opponent() {
        let name = super::identity::roster_label(
            &race.definition,
            opponent,
            roster.map_or(&[], |settings| settings.options.cars.as_slice()),
        );
        let _ = write!(status, "\nTarget car: {name}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use nfm_sim::{definition::RaceDefinition, race::Simulation, roster::PlayerCount};

    fn world(players: usize) -> World {
        let definition = RaceDefinition::practice(PlayerCount::new(players).unwrap());
        let simulation = Simulation::from_definition(&definition);
        let snapshot = simulation.snapshot();
        let mut world = World::new();
        world.insert_resource(definition.track().clone());
        world.insert_resource(Race {
            mode: Mode::offline(simulation),
            previous: snapshot.clone(),
            current: snapshot,
            definition: definition.into(),
            error: None,
            start: crate::race::StartSequence::Running,
        });
        world.init_resource::<crate::input::RestartRequest>();
        world.init_resource::<network::DisplayOptions>();
        world.init_resource::<CameraSettings>();
        world.init_resource::<super::super::NavigationSettings>();
        world.init_resource::<Assets<super::super::navigation::ArrowMaterial>>();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.init_resource::<crate::input::Prompts>();
        world.init_resource::<crate::race::RaceUi>();
        world.init_resource::<crate::input::ControllerInput>();
        world
    }

    #[test]
    fn race_progress_stays_visible_and_details_are_opt_in() {
        let mut world = world(1);
        world
            .run_system_once(|mut commands: Commands| {
                commands.spawn(Node::default()).with_children(spawn);
            })
            .unwrap();
        let progress = world
            .query_filtered::<Entity, With<RaceHud>>()
            .single(&world)
            .unwrap();
        world
            .run_system_once(super::super::navigation::update)
            .unwrap();
        world.run_system_once(update).unwrap();
        world.run_system_once(update_wasted).unwrap();
        let text = &world.get::<Text>(progress).unwrap().0;
        assert!(text.contains("POSITION 1 / 1    LAP 1 /"));
        assert!(!text.contains("Speed") && !text.contains("Drive"));
        let counter = world
            .query_filtered::<Entity, With<Wasted>>()
            .single(&world)
            .unwrap();
        assert_eq!(
            *world.get::<Visibility>(counter).unwrap(),
            Visibility::Hidden
        );
        let panel = world
            .query_filtered::<Entity, With<Details>>()
            .single(&world)
            .unwrap();
        assert_eq!(*world.get::<Visibility>(panel).unwrap(), Visibility::Hidden);
        world.resource_mut::<network::DisplayOptions>().details = true;
        world.run_system_once(update).unwrap();
        assert_eq!(
            *world.get::<Visibility>(panel).unwrap(),
            Visibility::Inherited
        );
        let text = &world.get::<Text>(panel).unwrap().0;
        assert!(text.contains("Meters to race point:"));
        assert!(text.contains("Speed") && text.contains("Checkpoint"));
        assert!(!text.contains("WASD"));
        world.resource_mut::<network::DisplayOptions>().details = false;
        world.run_system_once(update).unwrap();
        assert_eq!(*world.get::<Visibility>(panel).unwrap(), Visibility::Hidden);
    }

    #[test]
    fn wasted_count_tracks_opponents_including_when_viewing_another_car_and_resets() {
        let mut world = world(3);
        world
            .run_system_once(|mut commands: Commands| {
                commands.spawn(Node::default()).with_children(spawn);
            })
            .unwrap();
        {
            let mut race = world.resource_mut::<Race>();
            race.current.cars[0].physics.dest = true;
            race.current.cars[1].physics.dest = true;
        }
        world.run_system_once(update_wasted).unwrap();
        let counter = world
            .query_filtered::<Entity, With<Wasted>>()
            .single(&world)
            .unwrap();
        assert_eq!(world.get::<Text>(counter).unwrap().0, "WASTED 1 / 2");
        assert_eq!(
            *world.get::<Visibility>(counter).unwrap(),
            Visibility::Inherited
        );
        world.resource_mut::<CameraSettings>().spectated_player = Some(nfm_sim::race::PlayerId(2));
        world.run_system_once(update_wasted).unwrap();
        assert_eq!(world.get::<Text>(counter).unwrap().0, "WASTED 1 / 2");
        {
            let mut race = world.resource_mut::<Race>();
            for car in &mut race.current.cars {
                car.physics.dest = false;
            }
            race.current.race.restart.round += 1;
        }
        world.run_system_once(update_wasted).unwrap();
        assert_eq!(world.get::<Text>(counter).unwrap().0, "WASTED 0 / 2");
        {
            let mut race = world.resource_mut::<Race>();
            race.mode = Mode::Spectating {
                received: std::time::Instant::now(),
                interval: 0.1,
            };
            race.current.cars[0].physics.dest = true;
            race.current.cars[1].physics.dest = true;
        }
        world.run_system_once(update_wasted).unwrap();
        assert_eq!(world.get::<Text>(counter).unwrap().0, "WASTED 2 / 3");
    }
}
