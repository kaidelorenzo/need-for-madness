//! Persistent soundtrack information, following playback rather than preview selection.
use super::{Soundtrack, tracker::TrackerAudio};
use bevy::{picking::Pickable, prelude::*};

#[derive(Component)]
pub(super) struct Label;

#[derive(Component)]
pub(super) struct Status;

pub(super) fn spawn(mut commands: Commands) {
    commands
        .spawn((
            crate::presentation::AuxiliaryHud,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                right: px(12),
                bottom: px(48),
                max_width: percent(50),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::End,
                row_gap: px(2),
                overflow: Overflow::clip(),
                padding: UiRect::axes(px(6), px(2)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.03, 0.04, 0.65)),
            GlobalZIndex(90),
        ))
        .with_children(|parent| {
            parent.spawn((
                Label,
                Pickable::IGNORE,
                Text::new(""),
                TextLayout::default().with_no_wrap(),
                TextFont {
                    font_size: bevy::text::FontSize::Px(14.0),
                    ..default()
                },
                TextColor(Color::srgb(0.8, 0.84, 0.88)),
                Visibility::Hidden,
            ));
            parent.spawn((
                Status,
                Pickable::IGNORE,
                Text::new(""),
                TextLayout::default().with_no_wrap(),
                TextFont {
                    font_size: bevy::text::FontSize::Px(12.0),
                    ..default()
                },
                TextColor(Color::srgb(0.8, 0.84, 0.88)),
            ));
        });
}

pub(super) fn status(
    music: Res<Soundtrack>,
    sounds: Option<Res<super::effects::Sounds>>,
    ui: Option<Res<crate::race::RaceUi>>,
    mut labels: Query<&mut Text, With<Status>>,
) {
    let music = if music.muted || music.volume <= 0.0 {
        "Off"
    } else if ui.is_some_and(|ui| ui.is_open()) {
        "Paused"
    } else {
        "On"
    };
    let effects = sounds.map_or("--", |sounds| {
        if sounds.muted || sounds.volume <= 0.0 {
            "Off"
        } else {
            "On"
        }
    });
    let value = format!("Music: {music} | Effects: {effects}");
    for mut text in &mut labels {
        text.set_if_neq(Text::new(&value));
    }
}

pub(super) fn update(
    music: Res<Soundtrack>,
    assets: Res<Assets<TrackerAudio>>,
    mut labels: Query<(&mut Text, &mut Visibility), With<Label>>,
) {
    let playing = music.started && !music.failed;
    let name = playing.then(|| {
        let title = music
            .handle
            .as_ref()
            .and_then(|handle| assets.get(handle))
            .and_then(|audio| audio.title.as_deref());
        let fallback = music.track.as_ref().map(super::Track::path);
        let name = title
            .or_else(|| {
                fallback
                    .as_ref()
                    .and_then(|path| path.path().file_stem())
                    .and_then(|stem| stem.to_str())
            })
            .unwrap_or("Soundtrack");
        let mut characters = name.chars().filter(|c| !c.is_control());
        let mut name: String = characters.by_ref().take(60).collect();
        if characters.next().is_some() {
            name.push_str("...");
        }
        format!(
            "Now playing: {name}{}",
            if music.muted || music.volume <= 0.0 {
                " (muted)"
            } else {
                ""
            }
        )
    });
    for (mut text, mut visibility) in &mut labels {
        visibility.set_if_neq(if playing {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        text.set_if_neq(Text::new(name.as_deref().unwrap_or_default()));
    }
}
