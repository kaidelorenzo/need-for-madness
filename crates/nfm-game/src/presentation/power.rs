//! Read-only reserve display: the solver owns awards, pauses and countdown.
use super::{AuxiliaryHud, CameraSettings};
use crate::race::Race;
use bevy::prelude::*;

#[derive(Component)]
pub(super) struct Reserve;
#[derive(Component)]
pub(super) struct Fill;
#[derive(Component)]
pub(super) struct Label;
pub(super) fn spawn(commands: &mut Commands) {
    commands
        .spawn((
            AuxiliaryHud,
            super::RacePresentation,
            Reserve,
            Visibility::Hidden,
            Node {
                position_type: PositionType::Absolute,
                left: px(22),
                bottom: px(30),
                width: px(270),
                flex_direction: FlexDirection::Column,
                row_gap: px(8),
                ..default()
            },
        ))
        .with_children(|parent| {
            parent.spawn((
                Label,
                Text::new(""),
                TextColor(Color::srgb(1.0, 0.82, 0.2)),
                TextFont {
                    font_size: bevy::text::FontSize::Px(22.0),
                    ..default()
                },
            ));
            parent
                .spawn((
                    Node {
                        width: percent(100),
                        height: px(8),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(1.0, 0.82, 0.2, 0.2)),
                ))
                .with_children(|bar| {
                    bar.spawn((
                        Fill,
                        Node {
                            height: percent(100),
                            ..default()
                        },
                        BackgroundColor(Color::srgb(1.0, 0.82, 0.2)),
                    ));
                });
        });
}
pub(super) fn update(
    race: Res<Race>,
    camera: Res<CameraSettings>,
    mut roots: Query<&mut Visibility, With<Reserve>>,
    mut fills: Query<&mut Node, With<Fill>>,
    mut labels: Query<&mut Text, With<Label>>,
) {
    let car = &race.current.cars[race.viewed_player(camera.spectated_player)];
    let seconds = car.power_reserve_seconds();
    let active = seconds > 0.0 && !car.physics.is_destroyed() && !race.is_finished();
    for mut visibility in &mut roots {
        visibility.set_if_neq(if active {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    for mut node in &mut fills {
        let width = percent(
            (seconds * nfm_sim::race::LEGACY_UPDATES_PER_SECOND / 200.0).clamp(0.0, 1.0) * 100.0,
        );
        if node.width != width {
            node.width = width;
        }
    }
    for mut text in &mut labels {
        text.set_if_neq(Text::new(format!("SUPERCHARGED  {seconds:.1}s")));
    }
}
