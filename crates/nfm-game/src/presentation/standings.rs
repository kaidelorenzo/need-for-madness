//! Final, confirmed classification, with scrolling for large rosters.
use super::result::ResultOverlay;
use bevy::{
    input::mouse::{MouseScrollUnit, MouseWheel},
    prelude::*,
};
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
            ScrollPosition::default(),
            Node {
                display: Display::None,
                max_height: px(200),
                width: percent(90),
                max_width: px(700),
                overflow: Overflow::scroll_y(),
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
                TextColor(Color::WHITE),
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
        Text::new("R | Request restart (everyone must agree)\nScroll | More drivers"),
        TextFont {
            font_size: bevy::text::FontSize::Px(18.0),
            ..default()
        },
        TextColor(Color::WHITE),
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
pub(super) fn update(
    results: Query<&ResultOverlay>,
    mut wheel: MessageReader<MouseWheel>,
    mut lists: Query<(&mut Node, &ComputedNode, &mut ScrollPosition), With<Standings>>,
    mut footers: Query<&mut Node, (With<StandingsFooter>, Without<Standings>)>,
    mut rows: Query<(&mut Text, &mut Rows)>,
) {
    let standings = results.single().ok().and_then(ResultOverlay::standings);
    let delta = wheel
        .read()
        .map(|event| {
            event.y
                * match event.unit {
                    MouseScrollUnit::Line => 28.0,
                    MouseScrollUnit::Pixel => 1.0,
                }
        })
        .sum::<f32>();
    for (mut node, computed, mut scroll) in &mut lists {
        node.display = if standings.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if standings.is_some() {
            let maximum = (computed.content_size().y - computed.size().y).max(0.0)
                * computed.inverse_scale_factor();
            scroll.y = (scroll.y - delta).clamp(0.0, maximum);
        } else {
            scroll.y = 0.0;
        }
    }
    for (mut text, mut rows) in &mut rows {
        let round = standings.map(|(round, _)| round);
        if rows.round != round {
            text.0 = standings.map_or_else(String::new, |(_, text)| text.to_owned());
            rows.round = round;
        }
    }
    for mut node in &mut footers {
        node.display = if standings.is_some() {
            Display::Flex
        } else {
            Display::None
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nfm_sim::{
        race::{PlayerId, Simulation, Track, Victory},
        roster::PlayerCount,
    };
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
