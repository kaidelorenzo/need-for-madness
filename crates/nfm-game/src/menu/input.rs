//! Native UI navigation and the two explicit preview-browsing controls.
use super::{
    Action, Page,
    campaign::Campaigns,
    navigation::{Control, Intent, Press},
    settings::Panel,
};
use bevy::{
    ecs::system::SystemParam,
    input::{ButtonState, keyboard::KeyboardInput},
    input_focus::{
        FocusCause, directional_navigation::DirectionalNavigation, tab_navigation::TabIndex,
    },
    math::CompassOctant,
    prelude::*,
};
#[derive(SystemParam)]
pub(super) struct Devices<'w> {
    keys: Res<'w, ButtonInput<KeyCode>>,
    controller: Res<'w, crate::input::ControllerInput>,
    time: Res<'w, Time>,
    preparing: Option<Res<'w, super::offline::Preparing>>,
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

#[derive(Default)]
pub(super) struct Repeats {
    focus: SelectionRepeat,
    preview: SelectionRepeat,
}

pub(super) fn read(
    devices: Devices,
    menu: (
        Option<Res<Page>>,
        Res<Panel>,
        Res<Campaigns>,
        Res<crate::race::RaceUi>,
    ),
    mut widgets: (Query<(Entity, &Control, &TabIndex)>, DirectionalNavigation),
    mut writers: (MessageWriter<Action>, MessageWriter<Press>),
    mut events: MessageReader<KeyboardInput>,
    mut repeat: Local<Repeats>,
) {
    let (page, panel, campaigns, pause) = menu;
    if panel.closing {
        events.clear();
        return;
    }
    if page.is_none() && !panel.open && !pause.is_open() {
        events.clear();
        return;
    }
    if page.as_deref() == Some(&Page::Starting) {
        if devices.preparing.is_some()
            && (devices.keys.just_pressed(KeyCode::Escape)
                || devices
                    .controller
                    .just_pressed_action(crate::input::PromptAction::Back))
        {
            writers.0.write(Action::Back);
        }
        events.clear();
        return;
    }
    let editing = !panel.open
        && widgets
            .1
            .focus
            .get()
            .and_then(|e| widgets.0.get(e).ok())
            .is_some_and(|(_, control, _)| control.intent == Intent::Entry);
    let browsing = !panel.open
        && campaigns.reset.is_none()
        && page
            .as_deref()
            .is_some_and(|p| matches!(p, Page::Tracks | Page::Cars | Page::Lobby));
    let mut focus_taps = [0_usize; 2];
    let mut preview_taps = [0_usize; 2];
    for event in events
        .read()
        .filter(|event| event.state == ButtonState::Pressed)
    {
        if !event.repeat {
            match event.key_code {
                KeyCode::ArrowUp => focus_taps[0] += 1,
                KeyCode::ArrowDown => focus_taps[1] += 1,
                KeyCode::ArrowLeft if browsing => preview_taps[0] += 1,
                KeyCode::ArrowLeft if !editing => focus_taps[0] += 1,
                KeyCode::ArrowRight if browsing => preview_taps[1] += 1,
                KeyCode::ArrowRight if !editing => focus_taps[1] += 1,
                _ => {}
            }
        }
    }
    navigate(
        &devices,
        !editing && !browsing,
        focus_taps,
        &mut repeat.focus,
        &mut widgets.1,
        focus_endpoints(&widgets.0),
    );
    browse(
        &devices,
        browsing,
        preview_taps,
        &mut repeat.preview,
        &mut writers.0,
    );
    let keys = &devices.keys;
    let pad = &devices.controller;
    if keys.just_pressed(KeyCode::Escape)
        || pad.just_pressed_action(crate::input::PromptAction::Back)
    {
        // Race controls already handle Escape before Update.
        if (page.is_some() || panel.open)
            && let Some((entity, _, _)) = widgets.0.iter().find(|(_, control, _)| control.back)
        {
            writers.1.write(Press(entity));
        }
    } else if (keys.just_pressed(KeyCode::Enter)
        || (!editing && keys.just_pressed(KeyCode::Space))
        || pad.just_pressed_action(crate::input::PromptAction::Select))
        && let Some(entity) = widgets.1.focus.get()
    {
        if editing && page.as_deref() == Some(&Page::Paint) {
            writers.0.write(Action::Confirm);
        } else {
            writers.1.write(Press(entity));
        }
    }
}
fn focus_endpoints(controls: &Query<(Entity, &Control, &TabIndex)>) -> [Option<Entity>; 2] {
    let enabled = || controls.iter().filter(|(_, control, _)| control.enabled);
    [
        enabled()
            .max_by_key(|(_, _, index)| index.0)
            .map(|(entity, _, _)| entity),
        enabled()
            .min_by_key(|(_, _, index)| index.0)
            .map(|(entity, _, _)| entity),
    ]
}
fn navigate(
    devices: &Devices,
    horizontal_focus: bool,
    mut focus_taps: [usize; 2],
    repeat: &mut SelectionRepeat,
    navigation: &mut DirectionalNavigation,
    endpoints: [Option<Entity>; 2],
) {
    let keys = &devices.keys;
    let pad = &devices.controller;
    let focus_prev = keys.pressed(KeyCode::ArrowUp)
        || (horizontal_focus && keys.pressed(KeyCode::ArrowLeft))
        || pad.pressed_action(crate::input::PromptAction::MenuUp)
        || pad.pressed_action(crate::input::PromptAction::Left)
        || pad.navigation.y > 0.55
        || pad.navigation.x < -0.55;
    let focus_next = keys.pressed(KeyCode::ArrowDown)
        || (horizontal_focus && keys.pressed(KeyCode::ArrowRight))
        || pad.pressed_action(crate::input::PromptAction::MenuDown)
        || pad.pressed_action(crate::input::PromptAction::Right)
        || pad.navigation.y < -0.55
        || pad.navigation.x > 0.55;
    for (i, direction) in [false, true].into_iter().enumerate() {
        let key_tap = if direction {
            keys.just_pressed(KeyCode::ArrowDown)
                || (horizontal_focus && keys.just_pressed(KeyCode::ArrowRight))
        } else {
            keys.just_pressed(KeyCode::ArrowUp)
                || (horizontal_focus && keys.just_pressed(KeyCode::ArrowLeft))
        };
        if focus_taps[i] == 0 && key_tap {
            focus_taps[i] = 1;
        }
        let pad_tap = if direction {
            pad.just_pressed_action(crate::input::PromptAction::MenuDown)
                || pad.just_pressed_action(crate::input::PromptAction::Right)
        } else {
            pad.just_pressed_action(crate::input::PromptAction::MenuUp)
                || pad.just_pressed_action(crate::input::PromptAction::Left)
        };
        focus_taps[i] += usize::from(pad_tap);
    }
    if crate::input::tab_just_pressed(keys) {
        focus_taps[usize::from(!keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]))] += 1;
    }
    let direction = i8::from(focus_next) - i8::from(focus_prev);
    let count = repeat.advance(direction, focus_taps != [0, 0], devices.time.delta_secs());
    for (i, taps) in focus_taps.into_iter().enumerate() {
        for _ in 0..taps {
            move_focus(navigation, i, endpoints);
        }
    }
    for _ in 0..count {
        move_focus(navigation, usize::from(direction >= 0), endpoints);
    }
}
fn move_focus(
    navigation: &mut DirectionalNavigation,
    direction: usize,
    endpoints: [Option<Entity>; 2],
) {
    let octant = if direction == 0 {
        CompassOctant::North
    } else {
        CompassOctant::South
    };
    // Clicking the background clears Bevy's focus. Directional navigation needs
    // a starting node again; a stationary pointer must not prevent reacquisition.
    if navigation.navigate(octant).is_err()
        && let Some(entity) = endpoints[direction]
    {
        navigation.focus.set(entity, FocusCause::Navigated);
    }
}
fn browse(
    devices: &Devices,
    browsing: bool,
    mut preview_taps: [usize; 2],
    repeat: &mut SelectionRepeat,
    actions: &mut MessageWriter<Action>,
) {
    let keys = &devices.keys;
    let pad = &devices.controller;
    if browsing {
        for (i, key, button) in [
            (0, KeyCode::ArrowLeft, GamepadButton::LeftTrigger),
            (1, KeyCode::ArrowRight, GamepadButton::RightTrigger),
        ] {
            if preview_taps[i] == 0 && keys.just_pressed(key) {
                preview_taps[i] = 1;
            }
            preview_taps[i] += usize::from(pad.just_pressed(button));
        }
        let previous = keys.pressed(KeyCode::ArrowLeft)
            || pad.pressed_action(crate::input::PromptAction::Previous);
        let next = keys.pressed(KeyCode::ArrowRight)
            || pad.pressed_action(crate::input::PromptAction::Next);
        let direction = i8::from(next) - i8::from(previous);
        let count = repeat.advance(direction, preview_taps != [0, 0], devices.time.delta_secs());
        for (i, taps) in preview_taps.into_iter().enumerate() {
            for _ in 0..taps {
                actions.write(if i == 0 {
                    Action::Previous
                } else {
                    Action::Next
                });
            }
        }
        for _ in 0..count {
            actions.write(if direction < 0 {
                Action::Previous
            } else {
                Action::Next
            });
        }
    } else {
        repeat.advance(0, false, 0.0);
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
