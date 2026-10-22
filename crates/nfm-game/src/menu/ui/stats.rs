//! Selection ratings use the same normalized handling data for every car.
use super::{GOLD, Page, Selection, text};
use bevy::prelude::*;

#[derive(Component)]
pub(in crate::menu) struct Panel;
#[derive(Component)]
pub(in crate::menu) struct Fill(pub usize);

pub(super) fn spawn(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn((
            Panel,
            Node {
                display: Display::None,
                width: px(340),
                max_width: percent(100),
                flex_direction: FlexDirection::Column,
                row_gap: px(6),
                ..default()
            },
        ))
        .with_children(|panel| {
            for (index, label) in [
                "SPEED",
                "ACCELERATION",
                "HANDLING",
                "STUNTS",
                "STRENGTH",
                "ENDURANCE",
            ]
            .into_iter()
            .enumerate()
            {
                panel
                    .spawn(Node {
                        align_items: AlignItems::Center,
                        column_gap: px(12),
                        ..default()
                    })
                    .with_children(|row| {
                        row.spawn((
                            text(label, 14.0, Color::WHITE),
                            Node {
                                width: px(112),
                                flex_shrink: 0.0,
                                ..default()
                            },
                        ));
                        row.spawn((
                            Node {
                                flex_grow: 1.0,
                                height: px(10),
                                ..default()
                            },
                            BackgroundColor(Color::srgb(0.15, 0.18, 0.22)),
                        ))
                        .with_child((
                            Fill(index),
                            Node {
                                width: percent(0),
                                height: percent(100),
                                ..default()
                            },
                            BackgroundColor(GOLD),
                        ));
                    });
            }
        });
}

pub(in crate::menu) fn update(
    menu: (Res<Page>, Res<Selection>),
    library: Res<super::super::library::Library>,
    campaigns: Res<super::super::campaign::Campaigns>,
    browser: Res<super::super::browse::Browser>,
    network: Res<super::super::network::NetworkMenu>,
    mut panels: Query<&mut Node, (With<Panel>, Without<Fill>)>,
    mut fills: Query<(&Fill, &mut Node), Without<Panel>>,
) {
    let (page, selection) = menu;
    let ratings = library
        .cars
        .get(selection.car)
        .and_then(|car| car.spec)
        .filter(|_| {
            *page == Page::Cars
                && campaigns.reset.is_none()
                && !browser.empty(*page, &library, &campaigns, network.choice)
        })
        .map(nfm_content::ratings::Ratings::from_spec);
    for mut panel in &mut panels {
        let display = if ratings.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if panel.display != display {
            panel.display = display;
        }
    }
    if let Some(r) = ratings {
        let values = [
            r.speed,
            r.acceleration,
            r.handling,
            r.stunts,
            r.strength,
            r.endurance,
        ];
        for (fill, mut node) in &mut fills {
            let width = percent(values[fill.0]);
            if node.width != width {
                node.width = width;
            }
        }
    }
}
