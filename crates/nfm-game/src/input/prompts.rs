//! Local presentation preference, driven by deliberate input rather than connection state.
use bevy::{
    input::{
        ButtonState, InputSystems,
        gamepad::GamepadEvent,
        keyboard::KeyboardInput,
        mouse::{MouseButtonInput, MouseMotion, MouseWheel},
    },
    prelude::*,
};
use bevy_action_map::{
    binding::Control,
    device::{GamepadBrand, GamepadBrands},
};
use std::collections::HashMap;
mod actions;
mod art;
pub(crate) use actions::Action;
pub(crate) use art::{FixedInputIconText, Fonts as InputIconFonts, InputIconText};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Device {
    #[default]
    Mouse,
    Keyboard,
    Controller {
        entity: Entity,
        brand: GamepadBrand,
    },
}
#[derive(Resource, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Prompts {
    device: Device,
    glyphs: bool,
}

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct PromptFonts;

impl Prompts {
    pub(crate) fn styles(self) -> impl Iterator<Item = Self> {
        use GamepadBrand::{Generic, Nintendo, PlayStation, Xbox};
        [
            None,
            Some(Xbox),
            Some(PlayStation),
            Some(Nintendo),
            Some(Generic),
        ]
        .into_iter()
        .map(move |brand| Self {
            glyphs: self.glyphs,
            device: brand.map_or(Device::Keyboard, |brand| Device::Controller {
                entity: Entity::PLACEHOLDER,
                brand,
            }),
        })
    }

    pub(crate) fn same_style(self, other: Self) -> bool {
        self.brand() == other.brand() && self.glyphs == other.glyphs
    }

    pub fn mouse(self) -> bool {
        matches!(self.device, Device::Mouse)
    }
    pub fn controller(self) -> bool {
        matches!(self.device, Device::Controller { .. })
    }
    fn brand(self) -> Option<GamepadBrand> {
        match self.device {
            Device::Mouse | Device::Keyboard => None,
            Device::Controller { brand, .. } => Some(brand),
        }
    }
    pub fn action(self, action: Action) -> String {
        let controls: Vec<_> = if self.controller() {
            action
                .buttons()
                .iter()
                .copied()
                .map(Control::GamepadButton)
                .collect()
        } else if action == Action::Fly {
            action
                .keys()
                .iter()
                .copied()
                .map(Control::PhysicalKey)
                .collect()
        } else {
            vec![Control::PhysicalKey(action.keys()[0])]
        };
        controls
            .into_iter()
            .map(|control| {
                if self.glyphs
                    && let Some(glyph) = art::glyph(&control, self.brand())
                {
                    return glyph.to_string();
                }
                control
                    .fallback_label_for_brand(self.brand().unwrap_or(GamepadBrand::Generic))
                    .into_owned()
            })
            .collect::<Vec<_>>()
            .join(" + ")
    }
    pub fn badge(self, action: Action) -> String {
        let key = self.action(action);
        if key.chars().any(|c| ('\u{e000}'..='\u{f8ff}').contains(&c)) {
            key
        } else {
            format!("[{key}]")
        }
    }
    pub fn select(self) -> String {
        self.action(Action::Select)
    }
    pub fn back(self) -> String {
        self.action(Action::Back)
    }
    pub fn previous(self) -> String {
        self.action(Action::Previous)
    }
    pub fn next(self) -> String {
        self.action(Action::Next)
    }
    pub fn navigation(self, browse: bool, back: &str) -> String {
        let keys = format!(
            "{}/{}",
            self.action(Action::MenuUp),
            self.action(Action::MenuDown)
        );
        let prefix = if browse {
            format!("{}/{}: browse | ", self.previous(), self.next())
        } else {
            String::new()
        };
        format!(
            "{prefix}{keys}: choose | {}: select | {}: {back}",
            self.select(),
            self.back()
        )
    }
    pub fn controls(self) -> String {
        let a = |action| self.action(action);
        format!(
            "MENUS\n{} / {}: focus buttons (or left stick)\n{}: select | {}: back\n{} / {}: previous / next car or track\n\nDRIVING\n{} / {}: steer\n{}: accelerate | {}: brake / reverse\n{}: handbrake and tricks\n{} / {}: pitch during tricks\n{}: Up + Down during tricks\n{}: camera | {} / {}: look left / right\n{}: navigation target; cycle cars when wasted\n{}: race details | {}: pause menu\n{} / {}: music / effects mute\n{}: restart race",
            a(Action::MenuUp),
            a(Action::MenuDown),
            self.select(),
            self.back(),
            self.previous(),
            self.next(),
            a(Action::Left),
            a(Action::Right),
            a(Action::Accelerate),
            a(Action::Brake),
            a(Action::Trick),
            a(Action::TrickUp),
            a(Action::TrickDown),
            a(Action::Fly),
            a(Action::Camera),
            a(Action::LookLeft),
            a(Action::LookRight),
            a(Action::Navigation),
            a(Action::Details),
            a(Action::Pause),
            a(Action::Music),
            a(Action::Effects),
            a(Action::Restart),
        )
    }
}
pub(super) fn install(app: &mut App) {
    app.init_resource::<Prompts>()
        .init_resource::<GamepadBrands>()
        .add_systems(Startup, art::load)
        .add_systems(
            PostUpdate,
            art::apply
                .in_set(PromptFonts)
                .before(bevy::text::load_font_assets_into_font_collection)
                .before(bevy::ui::UiSystems::Prepare),
        )
        .add_message::<KeyboardInput>()
        .add_message::<GamepadEvent>()
        .add_message::<MouseButtonInput>()
        .add_message::<MouseMotion>()
        .add_message::<MouseWheel>()
        .add_systems(PreUpdate, track.after(InputSystems))
        .add_systems(PostUpdate, cursor_visibility);
}
// Accumulate net mouse displacement so slow movement counts, but small jitter
// does not immediately take over from keyboard/controller navigation.
#[derive(Default)]
struct Activity {
    axes: HashMap<(Entity, GamepadAxis), f32>,
    motion: Vec2,
}
fn cursor_visibility(
    prompts: Res<Prompts>,
    phase: Option<Res<State<crate::race::RacePhase>>>,
    pause: Option<Res<crate::race::RaceUi>>,
    settings: Option<Res<crate::menu::settings::Panel>>,
    mut windows: Query<
        (&Window, &mut bevy::window::CursorOptions),
        With<bevy::window::PrimaryWindow>,
    >,
) {
    let racing = phase.is_some_and(|phase| *phase.get() == crate::race::RacePhase::Racing)
        && !pause.is_some_and(|pause| pause.is_open())
        && !settings.is_some_and(|settings| settings.open);
    for (window, mut cursor) in &mut windows {
        let visible = !window.focused || (!racing && prompts.device == Device::Mouse);
        if cursor.visible != visible {
            cursor.visible = visible;
        }
    }
}
fn track(
    mut prompts: ResMut<Prompts>,
    mut keys: MessageReader<KeyboardInput>,
    mut pads: MessageReader<GamepadEvent>,
    mouse: (
        MessageReader<MouseButtonInput>,
        MessageReader<MouseMotion>,
        MessageReader<MouseWheel>,
    ),
    gamepads: Query<&Gamepad>,
    brands: Res<GamepadBrands>,
    mut activity: Local<Activity>,
) {
    let (mut buttons, mut motion, mut wheel) = mouse;
    let keyboard = keys
        .read()
        .any(|e| e.state == ButtonState::Pressed && !e.repeat);
    keys.clear();
    let click = buttons.read().any(|e| e.state == ButtonState::Pressed);
    buttons.clear();
    let movement: Vec2 = motion.read().map(|e| e.delta).sum();
    let scroll = wheel.read().any(|e| e.x != 0.0 || e.y != 0.0);
    wheel.clear();
    let mut controller = None;
    for event in pads.read() {
        match event {
            GamepadEvent::Button(e) => {
                if e.state == ButtonState::Pressed
                    && gamepads
                        .get(e.entity)
                        .is_ok_and(|pad| pad.just_pressed(e.button))
                {
                    controller = Some(e.entity);
                }
            }
            GamepadEvent::Axis(e) => {
                let last = activity.axes.entry((e.entity, e.axis)).or_default();
                if e.value.abs() < 0.25 {
                    *last = 0.0;
                } else if e.value.abs() >= 0.55 && (e.value - *last).abs() >= 0.15 {
                    *last = e.value;
                    controller = Some(e.entity);
                }
            }
            GamepadEvent::Connection(_) => {}
        }
    }
    activity
        .axes
        .retain(|(entity, _), _| gamepads.contains(*entity));
    activity.motion += movement;
    let mouse = click || scroll || activity.motion.length_squared() >= 4.0;
    let next = if keyboard {
        Device::Keyboard
    } else if mouse {
        Device::Mouse
    } else if let Some(entity) = controller {
        Device::Controller {
            entity,
            brand: brands.resolve(gamepads.get(entity).ok().and_then(Gamepad::vendor_id)),
        }
    } else if matches!(prompts.device, Device::Controller { entity, .. } if !gamepads.contains(entity))
    {
        Device::Keyboard
    } else {
        prompts.device
    };
    if keyboard || controller.is_some() || mouse {
        activity.motion = Vec2::ZERO;
    }
    if prompts.device != next {
        prompts.device = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::{
        gamepad::{GamepadAxisChangedEvent, RawGamepadButtonChangedEvent, RawGamepadEvent},
        keyboard::{Key, NativeKey},
        mouse::MouseButtonInput,
    };
    fn keyboard(app: &mut App) {
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::ArrowDown,
            logical_key: Key::Unidentified(NativeKey::Unidentified),
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
    }
    #[test]
    fn cursor_follows_mouse_keyboard_and_controller_without_grabbing() {
        use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::input::InputPlugin));
        install(&mut app);
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        let visible = |app: &App| app.world().get::<CursorOptions>(window).unwrap().visible;
        app.update();
        assert!(visible(&app));
        keyboard(&mut app);
        app.update();
        assert!(!visible(&app));
        for _ in 0..2 {
            app.world_mut().write_message(MouseMotion {
                delta: Vec2::new(0.75, 0.0),
            });
            app.update();
            assert!(!visible(&app), "small motion should not take over");
        }
        app.world_mut().write_message(MouseMotion {
            delta: Vec2::new(0.75, 0.0),
        });
        app.update();
        assert!(
            visible(&app),
            "slow deliberate motion accumulates across frames"
        );
        let pad = app.world_mut().spawn(Gamepad::default()).id();
        app.world_mut()
            .write_message(GamepadEvent::Axis(GamepadAxisChangedEvent::new(
                pad,
                GamepadAxis::LeftStickX,
                0.8,
            )));
        app.update();
        assert!(!visible(&app));
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Pressed,
            window,
        });
        app.update();
        assert!(visible(&app));
        assert_eq!(
            app.world().get::<CursorOptions>(window).unwrap().grab_mode,
            CursorGrabMode::None
        );
    }
    #[test]
    fn racing_hides_cursor_and_pause_and_focus_changes_restore_its_policy() {
        use crate::race::{PausePage, RacePhase, RaceUi};
        use bevy::window::{CursorOptions, PrimaryWindow};
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::input::InputPlugin,
            bevy::state::app::StatesPlugin,
        ));
        app.insert_state(RacePhase::Racing)
            .init_resource::<RaceUi>();
        install(&mut app);
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        let visible = |app: &App| app.world().get::<CursorOptions>(window).unwrap().visible;
        app.update();
        assert!(!visible(&app));
        app.world_mut().write_message(MouseMotion {
            delta: Vec2::new(10.0, 0.0),
        });
        app.update();
        assert!(!visible(&app), "mouse cannot reveal the racing cursor");
        app.world_mut().resource_mut::<RaceUi>().page = PausePage::Menu;
        app.update();
        assert!(visible(&app));
        keyboard(&mut app);
        app.update();
        assert!(!visible(&app), "keyboard pause navigation hides the cursor");
        app.world_mut().get_mut::<Window>(window).unwrap().focused = false;
        app.update();
        assert!(visible(&app));
        app.world_mut().get_mut::<Window>(window).unwrap().focused = true;
        app.update();
        assert!(!visible(&app));
        app.world_mut().write_message(MouseMotion {
            delta: Vec2::new(10.0, 0.0),
        });
        app.update();
        assert!(visible(&app));
        app.world_mut().resource_mut::<RaceUi>().page = PausePage::Closed;
        app.update();
        assert!(!visible(&app));
        app.world_mut()
            .resource_mut::<NextState<RacePhase>>()
            .set(RacePhase::Menu);
        app.update();
        assert!(visible(&app));
    }
    #[test]
    fn last_used_controller_supplies_brand_and_disconnect_falls_back_to_keyboard() {
        use bevy::input::gamepad::{GamepadConnection, GamepadConnectionEvent};
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::input::InputPlugin));
        install(&mut app);
        let mut last = Entity::PLACEHOLDER;
        for (vendor, expected, select, previous) in [
            (Some(0x045e), GamepadBrand::Xbox, "A", "LB"),
            (Some(0x054c), GamepadBrand::PlayStation, "Cross", "L1"),
            (Some(0x057e), GamepadBrand::Nintendo, "B", "L"),
            (None, GamepadBrand::Generic, "South Button", "Left Bumper"),
        ] {
            let pad = app.world_mut().spawn_empty().id();
            app.world_mut().write_message(GamepadConnectionEvent::new(
                pad,
                GamepadConnection::Connected {
                    name: "Controller".into(),
                    vendor_id: vendor,
                    product_id: None,
                },
            ));
            app.update();
            app.world_mut().write_message(RawGamepadEvent::Button(
                RawGamepadButtonChangedEvent::new(pad, GamepadButton::South, 1.0),
            ));
            app.update();
            let prompts = *app.world().resource::<Prompts>();
            assert_eq!(prompts.brand(), Some(expected));
            assert_eq!(prompts.select(), select);
            assert_eq!(prompts.previous(), previous);
            app.world_mut().write_message(RawGamepadEvent::Button(
                RawGamepadButtonChangedEvent::new(pad, GamepadButton::South, 0.0),
            ));
            app.update();
            last = pad;
        }
        app.world_mut().write_message(GamepadConnectionEvent::new(
            last,
            GamepadConnection::Disconnected,
        ));
        app.update();
        assert!(!app.world().resource::<Prompts>().controller());
        assert_eq!(app.world().resource::<Prompts>().select(), "Enter");
    }

    #[test]
    fn prompts_follow_deliberate_input_ignore_drift_and_recover_on_disconnect() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::input::InputPlugin));
        install(&mut app);
        let pad = app.world_mut().spawn(Gamepad::default()).id();
        app.update();
        assert!(
            !app.world().resource::<Prompts>().controller(),
            "connecting does not choose a device"
        );
        app.world_mut()
            .write_message(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(
                pad,
                GamepadButton::South,
                1.0,
            )));
        app.update();
        assert!(app.world().resource::<Prompts>().controller());
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::KeyQ,
            logical_key: Key::Unidentified(NativeKey::Unidentified),
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
        assert!(!app.world().resource::<Prompts>().controller());
        app.world_mut()
            .write_message(GamepadEvent::Axis(GamepadAxisChangedEvent::new(
                pad,
                GamepadAxis::LeftStickX,
                0.1,
            )));
        app.update();
        assert!(!app.world().resource::<Prompts>().controller());
        app.world_mut()
            .write_message(GamepadEvent::Axis(GamepadAxisChangedEvent::new(
                pad,
                GamepadAxis::LeftStickX,
                0.8,
            )));
        app.update();
        assert!(app.world().resource::<Prompts>().controller());
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Pressed,
            window: Entity::PLACEHOLDER,
        });
        app.update();
        assert!(!app.world().resource::<Prompts>().controller());
        app.world_mut()
            .write_message(GamepadEvent::Axis(GamepadAxisChangedEvent::new(
                pad,
                GamepadAxis::LeftStickX,
                0.81,
            )));
        app.update();
        assert!(
            !app.world().resource::<Prompts>().controller(),
            "held-stick noise must not steal keyboard/mouse prompts"
        );
        app.world_mut()
            .write_message(GamepadEvent::Axis(GamepadAxisChangedEvent::new(
                pad,
                GamepadAxis::LeftStickX,
                -0.8,
            )));
        app.update();
        assert!(app.world().resource::<Prompts>().controller());
        app.world_mut().despawn(pad);
        app.update();
        assert!(!app.world().resource::<Prompts>().controller());
    }
}
