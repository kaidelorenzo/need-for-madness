//! Final, confirmed classification, with scrolling for large rosters.
use crate::race::Race;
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
pub(super) struct Rows;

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
                Rows,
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
}
fn classification(snapshot: &Snapshot, definition: &RaceDefinition) -> String {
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
        let _ = writeln!(text, "{:>3}. {} — {state}", rank + 1, definition.label(*id));
    }
    text.push_str("R · Request restart (everyone must agree)\nScroll · More drivers");
    text
}
pub(super) fn update(
    race: Res<Race>,
    mut wheel: MessageReader<MouseWheel>,
    mut lists: Query<(&mut Node, &ComputedNode, &mut ScrollPosition), With<Standings>>,
    mut rows: Query<&mut Text, With<Rows>>,
) {
    let snapshot = race
        .official_snapshot()
        .filter(|snapshot| snapshot.race.outcome.is_finished());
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
        node.display = if snapshot.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if snapshot.is_some() {
            let maximum = (computed.content_size().y - computed.size().y).max(0.0)
                * computed.inverse_scale_factor();
            scroll.y = (scroll.y - delta).clamp(0.0, maximum);
        } else {
            scroll.y = 0.0;
        }
    }
    for mut text in &mut rows {
        text.0 = snapshot.map_or_else(String::new, |snapshot| {
            classification(snapshot, &race.definition)
        });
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
        let text = classification(&snapshot, &definition);
        assert!(
            text.contains(
                "1. Racer (P2) — Winner\n  2. Third — Finished\n  3. Racer (P1) — Wasted"
            )
        );
    }
}
