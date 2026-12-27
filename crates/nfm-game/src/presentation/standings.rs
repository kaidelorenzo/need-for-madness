//! Final, confirmed classification sized to the complete roster.
use super::result::ResultOverlay;
use bevy::prelude::*;
use nfm_sim::{
    definition::RaceDefinition,
    race::{Outcome, Snapshot},
};
use std::fmt::Write as _;
#[derive(Component)]
pub(super) struct Standings;
#[derive(Component)]
pub(super) struct StandingsFooter;
#[derive(Component)]
pub(super) struct Rows {
    round: Option<u32>,
}

pub(super) fn spawn(panel: &mut ChildSpawnerCommands) {
    panel
        .spawn((
            Standings,
            Node {
                display: Display::None,
                width: percent(90),
                max_width: px(700),
                flex_shrink: 0.0,
                margin: UiRect::top(px(16)),
                ..default()
            },
        ))
        .with_children(|list| {
            list.spawn((
                Rows { round: None },
                Node {
                    flex_shrink: 0.0,
                    ..default()
                },
                Text::new(""),
                TextFont {
                    font_size: bevy::text::FontSize::Px(18.0),
                    ..default()
                },
                crate::menu::theme::text(Color::WHITE),
            ));
        });
    panel.spawn((
        StandingsFooter,
        Node {
            display: Display::None,
            width: percent(90),
            max_width: px(700),
            flex_shrink: 0.0,
            margin: UiRect::top(px(8)),
            ..default()
        },
        Text::default(),
        TextFont {
            font_size: bevy::text::FontSize::Px(18.0),
            ..default()
        },
        crate::menu::theme::text(Color::WHITE),
    ));
}
pub(super) fn classification(
    snapshot: &Snapshot,
    definition: &RaceDefinition,
    cars: &[String],
) -> String {
    let mut text = String::from("FINAL STANDINGS\n");
    for (rank, id) in snapshot.race.standings.iter().enumerate() {
        let car = &snapshot.cars[usize::from(id.0)];
        let state = if matches!(snapshot.race.outcome, Outcome::Won { player, .. } if player == *id)
        {
            "Winner"
        } else if car.progress.eliminated_at.is_some() || car.physics.is_destroyed() {
            "Wasted"
        } else if car.progress.finished_at.is_some() {
            "Finished"
        } else {
            "Did not finish"
        };
        let _ = writeln!(
            text,
            "{:>3}. {} - {state}",
            rank + 1,
            super::identity::roster_label(definition, usize::from(id.0), cars)
        );
    }
    text
}
type FooterFilter = (With<StandingsFooter>, Without<Standings>, Without<Rows>);

pub(super) fn update(
    results: Query<&ResultOverlay>,
    prompts: Res<crate::input::Prompts>,
    race: Res<crate::race::Race>,
    mut lists: Query<&mut Node, With<Standings>>,
    mut footers: Query<(&mut Node, &mut Text), FooterFilter>,
    mut rows: Query<(&mut Text, &mut Rows)>,
) {
    let standings = results.single().ok().and_then(ResultOverlay::standings);
    for mut node in &mut lists {
        node.display = if standings.is_some() {
            Display::Flex
        } else {
            Display::None
        };
    }
    for (mut text, mut rows) in &mut rows {
        let round = standings.map(|(round, _)| round);
        if rows.round != round {
            text.0 = standings.map_or_else(String::new, |(_, text)| text.to_owned());
            rows.round = round;
        }
    }
    for (mut node, mut text) in &mut footers {
        let display = if standings.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
        if display == Display::None {
            // Bevy still prepares changed text on hidden UI nodes.
            continue;
        }
        let action = if matches!(race.mode, crate::race::Mode::Offline(_)) {
            "Restart race"
        } else {
            "Request restart (everyone must agree)"
        };
        text.set_if_neq(Text::new(format!(
            "{} | {action}",
            prompts.action(crate::input::PromptAction::Restart)
        )));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use nfm_sim::{
        race::{PlayerId, Simulation, Track, Victory},
        roster::PlayerCount,
    };

    #[test]
    fn hidden_footer_does_not_prepare_text_when_a_race_starts() {
        use crate::race::{Mode, Race, StartSequence};
        use std::sync::Arc;

        let definition = Arc::new(RaceDefinition::practice(PlayerCount::default()));
        let simulation = Simulation::from_definition(&definition);
        let snapshot = simulation.snapshot();
        let mut world = World::new();
        world.init_resource::<crate::input::Prompts>();
        world.insert_resource(Race {
            mode: Mode::offline(simulation),
            previous: snapshot.clone(),
            current: snapshot,
            error: None,
            definition,
            start: StartSequence::Running,
        });
        world.spawn(ResultOverlay::default());
        let footer = world.spawn((StandingsFooter, Text::default())).id();

        world.run_system_once(update).unwrap();

        assert_eq!(world.get::<Node>(footer).unwrap().display, Display::None);
        assert!(world.get::<Text>(footer).unwrap().is_empty());
    }

    #[test]
    fn final_classification_uses_snapshot_order_and_distinguishes_identical_names() {
        let definition = RaceDefinition::practice(PlayerCount::new(3).unwrap())
            .with_names(&["Racer".into(), "Racer".into(), "Third".into()])
            .unwrap();
        let mut snapshot = Simulation::new(Track::default()).snapshot();
        snapshot.cars = vec![snapshot.cars[0].clone(); 3];
        snapshot.race.standings = vec![PlayerId(1), PlayerId(2), PlayerId(0)];
        snapshot.race.outcome = Outcome::Won {
            player: PlayerId(1),
            by: Victory::Race,
        };
        snapshot.cars[2].progress.finished_at = Some(100);
        snapshot.cars[0].progress.eliminated_at = Some(80);
        let text = classification(&snapshot, &definition, &[]);
        assert!(
            text.contains(
                "1. Racer (P2) - Winner\n  2. Third - Finished\n  3. Racer (P1) - Wasted"
            )
        );
    }
    #[test]
    fn unique_bots_use_car_names_while_duplicate_bots_keep_their_identity() {
        let catalog = nfm_content::Catalog::embedded();
        let tornado = catalog.car("2000tornados").unwrap();
        let formula = catalog.car("formula7").unwrap();
        let definition = RaceDefinition::new(
            Track::default(),
            vec![tornado.clone(), tornado.clone(), formula.clone()],
            0,
        )
        .unwrap()
        .with_bots(2)
        .unwrap();
        let keys = vec![
            "2000tornados".into(),
            "2000tornados".into(),
            "formula7".into(),
        ];
        let mut snapshot = Simulation::from_definition(&definition).snapshot();
        snapshot.race.standings = vec![PlayerId(0), PlayerId(1), PlayerId(2)];
        let text = classification(&snapshot, &definition, &keys);
        assert!(text.contains("Player 1"));
        assert!(text.contains("Tornado Shark"));
        assert!(text.contains("Formula 7"));
        assert!(!text.contains("Bot "));
        let duplicates =
            RaceDefinition::new(Track::default(), vec![formula, tornado.clone(), tornado], 0)
                .unwrap()
                .with_bots(2)
                .unwrap();
        let keys = vec![
            "formula7".into(),
            "2000tornados".into(),
            "2000tornados".into(),
        ];
        let text = classification(&snapshot, &duplicates, &keys);
        assert!(text.contains("Bot 1"));
        assert!(text.contains("Bot 2"));
    }
}
