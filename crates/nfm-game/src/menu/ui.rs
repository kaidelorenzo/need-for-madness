//! Keyboard shortcuts and a passive menu overlay.
use super::{Action, Page, PreviewStatus, Selection, preview::Scene};
use crate::{content::CAR_LABELS, presentation::AuxiliaryHud, race::RacePhase};
use bevy::{
    input::{ButtonState, keyboard::KeyboardInput},
    prelude::*,
};

#[derive(Component)]
pub(super) struct Backdrop;
const GOLD: Color = Color::srgb(1.0, 0.78, 0.23);
#[derive(Component)]
pub(super) enum Label {
    Title,
    Context,
    Hint,
}
fn text(value: &str, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(value),
        TextFont {
            font_size: bevy::text::FontSize::Px(size),
            ..default()
        },
        TextColor(color),
    )
}
pub(super) fn spawn(mut commands: Commands) {
    commands
        .spawn((
            AuxiliaryHud,
            Backdrop,
            BackgroundColor(Color::srgb(0.025, 0.035, 0.05)),
            DespawnOnExit(RacePhase::Menu),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                padding: UiRect::all(px(28)),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::SpaceBetween,
                ..default()
            },
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(6),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.02, 0.03, 0.04, 0.65)),
            ))
            .with_children(|header| {
                header.spawn(text("NEED FOR MADNESS", 34.0, GOLD));
                header.spawn(text("SINGLE PLAYER", 14.0, Color::WHITE));
            });
            root.spawn((
                Node {
                    padding: UiRect::all(px(22)),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(12),
                    border_radius: BorderRadius::all(px(10)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.025, 0.035, 0.05, 0.92)),
            ))
            .with_children(|panel| {
                panel.spawn((Label::Context, text("CHOOSE A TRACK", 14.0, GOLD)));
                panel.spawn((Label::Title, text("Loading preview...", 30.0, Color::WHITE)));
                panel.spawn((
                    Label::Hint,
                    text(
                        "Left / Right: choose track   |   C: select car   |   Enter: start",
                        16.0,
                        Color::srgb(0.75, 0.8, 0.86),
                    ),
                ));
            });
        });
}
#[derive(Default)]
pub(super) struct SelectionRepeat {
    direction: i8,
    elapsed: f32,
    next: f32,
}
impl SelectionRepeat {
    fn advance(&mut self, direction: i8, tapped: bool, dt: f32) -> usize {
        if direction == 0 || direction != self.direction || tapped {
            self.direction = direction;
            self.elapsed = 0.0;
            self.next = 0.35;
            return usize::from(direction != 0 && !tapped);
        }
        self.elapsed += dt;
        let mut count = 0;
        while self.elapsed >= self.next {
            self.next += 0.10;
            count += 1;
        }
        count
    }
}
pub(super) fn input(
    keys: Res<ButtonInput<KeyCode>>,
    controller: Res<crate::input::ControllerInput>,
    page: Res<Page>,
    mut actions: MessageWriter<Action>,
    mut events: MessageReader<KeyboardInput>,
    time: Res<Time>,
    mut repeat: Local<SelectionRepeat>,
) {
    let mut taps = [0_usize; 2];
    for event in events
        .read()
        .filter(|event| event.state == ButtonState::Pressed && !event.repeat)
    {
        match event.key_code {
            KeyCode::ArrowLeft => taps[0] += 1,
            KeyCode::ArrowRight => taps[1] += 1,
            _ => {}
        }
    }
    if *page == Page::Starting {
        return;
    }
    for (index, key, button, action) in [
        (
            0,
            KeyCode::ArrowLeft,
            GamepadButton::DPadLeft,
            Action::Previous,
        ),
        (
            1,
            KeyCode::ArrowRight,
            GamepadButton::DPadRight,
            Action::Next,
        ),
    ] {
        if taps[index] == 0 && keys.just_pressed(key) {
            taps[index] += 1;
        }
        if controller.just_pressed(button) {
            taps[index] += 1;
        }
        for _ in 0..taps[index] {
            actions.write(action);
        }
    }
    let left = keys.pressed(KeyCode::ArrowLeft) || controller.pressed(GamepadButton::DPadLeft);
    let right = keys.pressed(KeyCode::ArrowRight) || controller.pressed(GamepadButton::DPadRight);
    let direction = i8::from(right) - i8::from(left);
    for _ in 0..repeat.advance(direction, taps != [0, 0], time.delta_secs()) {
        actions.write(if direction < 0 {
            Action::Previous
        } else {
            Action::Next
        });
    }
    let action = if keys.just_pressed(KeyCode::KeyC) || controller.just_pressed(GamepadButton::West)
    {
        Some(Action::SelectCar)
    } else if keys.just_pressed(KeyCode::Escape) || controller.just_pressed(GamepadButton::East) {
        Some(Action::Back)
    } else if keys.just_pressed(KeyCode::Enter)
        || controller.just_pressed(GamepadButton::South)
        || controller.just_pressed(GamepadButton::Start)
    {
        Some(Action::Confirm)
    } else {
        None
    };
    if let Some(action) = action {
        actions.write(action);
    }
}
pub(super) fn update(
    menu: (Res<Page>, Res<Selection>, Res<PreviewStatus>),
    scene: Option<Res<Scene>>,
    controller: Res<crate::input::ControllerInput>,
    mut texts: Query<(&Label, &mut Text)>,
    mut backdrop: Query<&mut BackgroundColor, With<Backdrop>>,
) {
    let (page, selection, status) = menu;
    for mut color in &mut backdrop {
        color.set_if_neq(BackgroundColor(
            if matches!(*status, PreviewStatus::Ready) {
                Color::NONE
            } else {
                Color::srgb(0.025, 0.035, 0.05)
            },
        ));
    }
    for (label, mut value) in &mut texts {
        let content = match label {
            Label::Title if matches!(*status, PreviewStatus::Loading) => {
                if *page == Page::Cars {
                    format!("{} - Loading preview...", CAR_LABELS[selection.car])
                } else {
                    format!("Track {} - Loading preview...", selection.stage + 1)
                }
            }
            Label::Title if matches!(*status, PreviewStatus::Failed(_)) => {
                "Preview unavailable".into()
            }
            Label::Title if *page == Page::Cars => CAR_LABELS[selection.car].into(),
            Label::Title => scene
                .as_ref()
                .map_or_else(String::new, |scene| scene.title.clone()),
            Label::Context if *page == Page::Cars => {
                format!("CHOOSE YOUR CAR   /   {} OF 16", selection.car + 1)
            }
            Label::Context => format!("CHOOSE A TRACK   /   {} OF 32", selection.stage + 1),
            Label::Hint if *page == Page::Starting => "Heading to the starting grid...".into(),
            Label::Hint if matches!(*status, PreviewStatus::Failed(_)) => {
                let PreviewStatus::Failed(error) = &*status else {
                    unreachable!()
                };
                format!("{error} - choose another selection to retry")
            }
            Label::Hint if controller.connected && *page == Page::Cars => {
                "D-pad: car | Bottom/Right: done | Stick clicks: music/effects mute".into()
            }
            Label::Hint if controller.connected => {
                "D-pad: track | Left button: car | Bottom/Start: race | Right: quit".into()
            }
            Label::Hint if *page == Page::Cars => {
                "Left/Right: car | Automatic orbit | Enter/Esc: done | M: music".into()
            }
            Label::Hint => {
                "Left/Right: track | C: car | Enter: start | M: music | Esc: quit".into()
            }
        };
        if **value != content {
            **value = content;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn held_selection_repeats_by_elapsed_time_and_taps_reset_the_delay() {
        for hz in [30_u16, 60, 120, 240] {
            let mut repeat = SelectionRepeat::default();
            assert_eq!(repeat.advance(1, true, 0.0), 0);
            let count: usize = (0..hz)
                .map(|_| repeat.advance(1, false, 1.0 / f32::from(hz)))
                .sum();
            assert_eq!(count, 7, "{hz} Hz");
            assert_eq!(repeat.advance(1, true, 0.1), 0);
            assert_eq!(repeat.advance(1, false, 0.2), 0);
            assert_eq!(repeat.advance(1, false, 0.16), 1);
            assert_eq!(repeat.advance(-1, true, 0.0), 0);
            assert_eq!(repeat.advance(-1, false, 0.2), 0);
            assert_eq!(repeat.advance(0, false, 0.5), 0);
        }
    }
}
