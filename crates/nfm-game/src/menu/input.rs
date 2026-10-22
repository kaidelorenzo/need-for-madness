//! Keyboard/controller intent, held selection repeat, and bounded text entry.
use super::{Action, Page, network::NetworkMenu};
use bevy::{
    ecs::system::SystemParam,
    input::{ButtonState, keyboard::KeyboardInput},
    prelude::*,
};
#[derive(SystemParam)]
pub(super) struct Devices<'w> {
    keys: Res<'w, ButtonInput<KeyCode>>,
    controller: Res<'w, crate::input::ControllerInput>,
    time: Res<'w, Time>,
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
pub(super) fn read(
    devices: Devices,
    page: Res<Page>,
    mut actions: MessageWriter<Action>,
    mut events: MessageReader<KeyboardInput>,
    mut repeat: Local<SelectionRepeat>,
    mut network: ResMut<NetworkMenu>,
    settings: Res<super::settings::Panel>,
) {
    if settings.open {
        events.clear();
        return;
    }
    let taps = read_events(&mut events, *page, &devices.keys, &mut network);
    if *page == Page::Starting {
        return;
    }
    if !page.accepts_text() {
        navigate(&devices, *page, taps, &mut repeat, &mut actions);
    }
    if matches!(*page, Page::Tracks | Page::Cars | Page::Lobby) {
        for (key, pad, action) in [
            (
                KeyCode::ArrowUp,
                GamepadButton::DPadUp,
                Action::PreviousCategory,
            ),
            (
                KeyCode::ArrowDown,
                GamepadButton::DPadDown,
                Action::NextCategory,
            ),
        ] {
            if devices.keys.just_pressed(key) || devices.controller.just_pressed(pad) {
                actions.write(action);
            }
        }
    }
    if let Some(action) = shortcut(&devices, page.accepts_text()) {
        actions.write(action);
    }
}
fn read_events(
    events: &mut MessageReader<KeyboardInput>,
    page: Page,
    keys: &ButtonInput<KeyCode>,
    network: &mut NetworkMenu,
) -> [usize; 2] {
    let mut taps = [0; 2];
    for event in events.read().filter(|e| e.state == ButtonState::Pressed) {
        if page.accepts_text() {
            let value = if page == Page::Address {
                &mut network.address
            } else {
                &mut network.nickname
            };
            if event.key_code == KeyCode::Backspace {
                value.pop();
            } else if !keys.any_pressed([
                KeyCode::ControlLeft,
                KeyCode::ControlRight,
                KeyCode::SuperLeft,
                KeyCode::SuperRight,
            ]) && let Some(text) = &event.text
            {
                let limit = if page == Page::Address { 128 } else { 24 };
                for c in text.chars().filter(|c| !c.is_control()) {
                    if value.chars().count() < limit {
                        value.push(c);
                    }
                }
            }
            network.error = None;
        } else if !event.repeat {
            match event.key_code {
                KeyCode::ArrowLeft => taps[0] += 1,
                KeyCode::ArrowRight => taps[1] += 1,
                KeyCode::ArrowUp if page.is_navigation() => taps[0] += 1,
                KeyCode::ArrowDown if page.is_navigation() => taps[1] += 1,
                _ => {}
            }
        }
    }
    taps
}
fn navigate(
    devices: &Devices,
    page: Page,
    mut taps: [usize; 2],
    repeat: &mut SelectionRepeat,
    actions: &mut MessageWriter<Action>,
) {
    let keys = &devices.keys;
    let controller = &devices.controller;
    for (i, key, vertical, pad, pad_vertical, action) in [
        (
            0,
            KeyCode::ArrowLeft,
            KeyCode::ArrowUp,
            GamepadButton::DPadLeft,
            GamepadButton::DPadUp,
            Action::Previous,
        ),
        (
            1,
            KeyCode::ArrowRight,
            KeyCode::ArrowDown,
            GamepadButton::DPadRight,
            GamepadButton::DPadDown,
            Action::Next,
        ),
    ] {
        if taps[i] == 0
            && (keys.just_pressed(key) || (page.is_navigation() && keys.just_pressed(vertical)))
        {
            taps[i] += 1;
        }
        if controller.just_pressed(pad)
            || (page.is_navigation() && controller.just_pressed(pad_vertical))
        {
            taps[i] += 1;
        }
        for _ in 0..taps[i] {
            actions.write(action);
        }
    }
    let left = keys.pressed(KeyCode::ArrowLeft)
        || controller.pressed(GamepadButton::DPadLeft)
        || (page.is_navigation()
            && (keys.pressed(KeyCode::ArrowUp) || controller.pressed(GamepadButton::DPadUp)));
    let right = keys.pressed(KeyCode::ArrowRight)
        || controller.pressed(GamepadButton::DPadRight)
        || (page.is_navigation()
            && (keys.pressed(KeyCode::ArrowDown) || controller.pressed(GamepadButton::DPadDown)));
    let direction = i8::from(right) - i8::from(left);
    for _ in 0..repeat.advance(direction, taps != [0, 0], devices.time.delta_secs()) {
        actions.write(if direction < 0 {
            Action::Previous
        } else {
            Action::Next
        });
    }
}
fn shortcut(devices: &Devices, editing: bool) -> Option<Action> {
    let keys = &devices.keys;
    let controller = &devices.controller;
    if keys.just_pressed(KeyCode::Escape) || controller.just_pressed(GamepadButton::East) {
        return Some(Action::Back);
    }
    if keys.just_pressed(KeyCode::Enter)
        || controller.just_pressed(GamepadButton::South)
        || controller.just_pressed(GamepadButton::Start)
    {
        return Some(Action::Confirm);
    }
    if editing {
        return None;
    }
    [
        (
            KeyCode::Delete,
            Some(GamepadButton::LeftThumb),
            Action::ResetProgress,
        ),
        (KeyCode::F3, Some(GamepadButton::Select), Action::Preset),
        (KeyCode::KeyC, Some(GamepadButton::West), Action::SelectCar),
        (KeyCode::KeyR, Some(GamepadButton::North), Action::Ready),
        (KeyCode::KeyB, None, Action::Bots),
        (KeyCode::KeyL, None, Action::Laps),
        (KeyCode::KeyH, None, Action::Capacity),
        (KeyCode::F2, None, Action::Nickname),
        (
            KeyCode::KeyP,
            Some(GamepadButton::RightTrigger),
            Action::Paint,
        ),
    ]
    .into_iter()
    .find_map(|(key, pad, action)| {
        (keys.just_pressed(key) || pad.is_some_and(|p| controller.just_pressed(p)))
            .then_some(action)
    })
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
