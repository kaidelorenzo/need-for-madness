//! Persistent soundtrack information, following playback rather than preview selection.
use super::{Soundtrack, tracker::TrackerAudio};
use bevy::{picking::Pickable, prelude::*};

#[derive(Component)]
pub(super) struct Label;

pub(super) fn spawn(mut commands: Commands) {
    commands.spawn((
        Label,
        crate::presentation::AuxiliaryHud,
        Pickable::IGNORE,
        Text::new(""),
        TextLayout::default().with_no_wrap(),
        TextFont {
            font_size: bevy::text::FontSize::Px(14.0),
            ..default()
        },
        TextColor(Color::srgb(0.8, 0.84, 0.88)),
        Node {
            position_type: PositionType::Absolute,
            right: px(12),
            top: px(44),
            max_width: percent(50),
            overflow: Overflow::clip(),
            padding: UiRect::axes(px(6), px(2)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.02, 0.03, 0.04, 0.65)),
        Visibility::Hidden,
        GlobalZIndex(90),
    ));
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
