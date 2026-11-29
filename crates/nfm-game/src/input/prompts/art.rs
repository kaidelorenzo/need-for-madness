//! Bundled Kenney glyphs, rendered by Bevy's normal font fallback machinery.
use super::Prompts;
use bevy::{prelude::*, text::FontSource};
use bevy_action_map::{binding::Control, device::GamepadBrand};
use std::{collections::HashMap, sync::LazyLock};

struct Face {
    bytes: &'static [u8],
    map: &'static str,
}
const FACES: [Face; 4] = [
    Face {
        bytes: include_bytes!("../../../../../assets/ui/input/keyboard.ttf"),
        map: include_str!("../../../../../assets/ui/input/keyboard.txt"),
    },
    Face {
        bytes: include_bytes!("../../../../../assets/ui/input/xbox.ttf"),
        map: include_str!("../../../../../assets/ui/input/xbox.txt"),
    },
    Face {
        bytes: include_bytes!("../../../../../assets/ui/input/playstation.ttf"),
        map: include_str!("../../../../../assets/ui/input/playstation.txt"),
    },
    Face {
        bytes: include_bytes!("../../../../../assets/ui/input/nintendo.ttf"),
        map: include_str!("../../../../../assets/ui/input/nintendo.txt"),
    },
];
static MAPS: LazyLock<Vec<HashMap<&'static str, char>>> = LazyLock::new(|| {
    FACES
        .iter()
        .map(|face| {
            face.map
                .lines()
                .map(|line| {
                    let (name, code) = line.split_once(": U+").expect("bundled character map");
                    let code = u32::from_str_radix(code.trim(), 16).expect("bundled codepoint");
                    (name, char::from_u32(code).expect("bundled glyph"))
                })
                .collect()
        })
        .collect()
});

fn face(brand: Option<GamepadBrand>) -> Option<usize> {
    match brand {
        None => Some(0),
        Some(GamepadBrand::Xbox) => Some(1),
        Some(GamepadBrand::PlayStation) => Some(2),
        Some(GamepadBrand::Nintendo) => Some(3),
        Some(GamepadBrand::Generic) => None,
    }
}

pub(super) fn glyph(control: &Control, brand: Option<GamepadBrand>) -> Option<char> {
    let index = face(brand)?;
    let name = match control {
        Control::PhysicalKey(key) => {
            let label = match key {
                KeyCode::Enter => "enter".into(),
                KeyCode::Escape => "escape".into(),
                KeyCode::ArrowUp => "arrow_up".into(),
                KeyCode::ArrowDown => "arrow_down".into(),
                KeyCode::ArrowLeft => "arrow_left".into(),
                KeyCode::ArrowRight => "arrow_right".into(),
                _ => (*control).fallback_label().to_lowercase(),
            };
            format!("keyboard_{label}_outline")
        }
        Control::GamepadButton(button) => button_glyph(*button, brand?)?,
        _ => return None,
    };
    MAPS[index].get(name.as_str()).copied()
}

fn button_glyph(button: GamepadButton, brand: GamepadBrand) -> Option<String> {
    use GamepadButton::{
        DPadDown, DPadLeft, DPadRight, DPadUp, East, LeftThumb, LeftTrigger, LeftTrigger2, North,
        RightThumb, RightTrigger, RightTrigger2, Select, South, Start, West,
    };
    let (prefix, key) = match brand {
        GamepadBrand::Xbox => (
            "xbox",
            match button {
                South => "button_a",
                East => "button_b",
                West => "button_x",
                North => "button_y",
                LeftTrigger => "lb",
                RightTrigger => "rb",
                LeftTrigger2 => "lt",
                RightTrigger2 => "rt",
                Select => "button_view",
                Start => "button_menu",
                LeftThumb => "ls",
                RightThumb => "rs",
                DPadUp => "dpad_up",
                DPadDown => "dpad_down",
                DPadLeft => "dpad_left",
                DPadRight => "dpad_right",
                _ => return None,
            },
        ),
        GamepadBrand::PlayStation => (
            "playstation",
            match button {
                South => "button_cross",
                East => "button_circle",
                West => "button_square",
                North => "button_triangle",
                LeftTrigger => "trigger_l1",
                RightTrigger => "trigger_r1",
                LeftTrigger2 => "trigger_l2",
                RightTrigger2 => "trigger_r2",
                Select => return Some("playstation5_button_create_outline".into()),
                Start => return Some("playstation5_button_options_outline".into()),
                LeftThumb => "button_l3",
                RightThumb => "button_r3",
                DPadUp => "dpad_up",
                DPadDown => "dpad_down",
                DPadLeft => "dpad_left",
                DPadRight => "dpad_right",
                _ => return None,
            },
        ),
        GamepadBrand::Nintendo => (
            "switch",
            match button {
                South => "button_b",
                East => "button_a",
                West => "button_y",
                North => "button_x",
                LeftTrigger => "button_l",
                RightTrigger => "button_r",
                LeftTrigger2 => "button_zl",
                RightTrigger2 => "button_zr",
                Select => "button_minus",
                Start => "button_plus",
                LeftThumb => "stick_l_press",
                RightThumb => "stick_r_press",
                DPadUp => "up",
                DPadDown => "down",
                DPadLeft => "left",
                DPadRight => "right",
                _ => return None,
            },
        ),
        GamepadBrand::Generic => return None,
    };
    let outlined = format!("{prefix}_{key}_outline");
    let index = face(Some(brand))?;
    Some(if MAPS[index].contains_key(outlined.as_str()) {
        outlined
    } else {
        format!("{prefix}_{key}")
    })
}

#[derive(Resource)]
pub(crate) struct Fonts(Vec<Handle<Font>>);

impl Fonts {
    pub(crate) fn current(&self, prompts: Prompts) -> Option<&Handle<Font>> {
        face(prompts.brand()).map(|index| &self.0[index])
    }

    pub(crate) fn source(&self, prompts: Prompts) -> FontSource {
        self.current(prompts)
            .map_or_else(FontSource::default, |handle| {
                FontSource::list([FontSource::default(), FontSource::from(handle.clone())])
            })
    }
}

/// Labels which use the active device's icon font even while empty.
#[derive(Component)]
pub(crate) struct InputIconText;

/// Text with an explicit font for a prepared input style.
#[derive(Component)]
pub(crate) struct FixedInputIconText;

pub(super) fn load(
    mut commands: Commands,
    fonts: Option<ResMut<Assets<Font>>>,
    mut prompts: ResMut<Prompts>,
) {
    let Some(mut fonts) = fonts else {
        return;
    };
    let handles = FACES
        .iter()
        .map(|face| fonts.add(Font::from_bytes(face.bytes.to_vec())))
        .collect();
    commands.insert_resource(Fonts(handles));
    prompts.glyphs = true;
}

pub(super) fn apply(
    prompts: Res<Prompts>,
    fonts: Option<Res<Fonts>>,
    mut text: Query<(&Text, &mut TextFont, Has<InputIconText>), Without<FixedInputIconText>>,
) {
    let Some(fonts) = fonts else {
        return;
    };
    let icon_font = fonts.current(*prompts);
    let source = fonts.source(*prompts);
    for (text, mut font, uses_icons) in &mut text {
        if (uses_icons
            || icon_font.is_some() && text.chars().any(|c| ('\u{e000}'..='\u{f8ff}').contains(&c)))
            && font.font != source
        {
            font.font = source.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use read_fonts::{FontRef, TableProvider};

    #[test]
    fn empty_icon_label_tracks_the_active_prompt_font() {
        use super::super::Device;

        let mut world = World::new();
        world.init_resource::<Prompts>();
        world.init_resource::<Assets<Font>>();
        world.run_system_once(load).unwrap();
        let label = world.spawn((Text::default(), InputIconText)).id();
        let plain = world.spawn(Text::default()).id();

        for device in [
            Device::Mouse,
            Device::Controller {
                entity: Entity::PLACEHOLDER,
                brand: GamepadBrand::Xbox,
            },
            Device::Controller {
                entity: Entity::PLACEHOLDER,
                brand: GamepadBrand::Generic,
            },
            Device::Keyboard,
        ] {
            world.resource_mut::<Prompts>().device = device;
            let prompts = *world.resource::<Prompts>();
            let expected = world.resource::<Fonts>().current(prompts).map_or_else(
                FontSource::default,
                |handle| {
                    FontSource::list([FontSource::default(), FontSource::from(handle.clone())])
                },
            );
            world.run_system_once(apply).unwrap();
            assert_eq!(world.get::<TextFont>(label).unwrap().font, expected);
            assert_eq!(
                world.get::<TextFont>(plain).unwrap().font,
                FontSource::default()
            );
            let tick = world
                .entity(label)
                .get_ref::<TextFont>()
                .unwrap()
                .last_changed();
            world.increment_change_tick();
            world.get_mut::<Text>(label).unwrap().0 =
                prompts.action(super::super::Action::Navigation);
            world.run_system_once(apply).unwrap();
            assert_eq!(
                world
                    .entity(label)
                    .get_ref::<TextFont>()
                    .unwrap()
                    .last_changed(),
                tick
            );
            world.get_mut::<Text>(label).unwrap().0.clear();
        }
    }

    #[test]
    fn required_controller_and_keyboard_glyphs_exist_in_the_bundled_fonts() {
        use GamepadButton::{
            DPadDown, DPadLeft, DPadRight, DPadUp, East, LeftThumb, LeftTrigger, LeftTrigger2,
            North, RightThumb, RightTrigger, RightTrigger2, Select, South, Start, West,
        };
        for brand in [
            GamepadBrand::Xbox,
            GamepadBrand::PlayStation,
            GamepadBrand::Nintendo,
        ] {
            let font = FontRef::new(FACES[face(Some(brand)).unwrap()].bytes).unwrap();
            for button in [
                South,
                East,
                North,
                West,
                LeftTrigger,
                RightTrigger,
                LeftTrigger2,
                RightTrigger2,
                Select,
                Start,
                LeftThumb,
                RightThumb,
                DPadUp,
                DPadDown,
                DPadLeft,
                DPadRight,
            ] {
                let symbol = glyph(&Control::GamepadButton(button), Some(brand))
                    .unwrap_or_else(|| panic!("missing {brand:?} {button:?}"));
                assert!(
                    font.cmap().unwrap().map_codepoint(symbol).is_some(),
                    "{brand:?} {button:?}"
                );
            }
        }
        let font = FontRef::new(FACES[0].bytes).unwrap();
        for key in [
            KeyCode::Enter,
            KeyCode::Escape,
            KeyCode::Space,
            KeyCode::Tab,
            KeyCode::ArrowUp,
            KeyCode::ArrowDown,
            KeyCode::ArrowLeft,
            KeyCode::ArrowRight,
            KeyCode::KeyV,
            KeyCode::KeyZ,
            KeyCode::KeyX,
            KeyCode::KeyR,
            KeyCode::KeyM,
            KeyCode::KeyN,
            KeyCode::F3,
        ] {
            let symbol = glyph(&Control::PhysicalKey(key), None)
                .unwrap_or_else(|| panic!("missing {key:?}"));
            assert!(font.cmap().unwrap().map_codepoint(symbol).is_some());
        }
        assert_eq!(
            glyph(&Control::GamepadButton(South), Some(GamepadBrand::Nintendo)),
            MAPS[3].get("switch_button_b_outline").copied()
        );
        assert!(glyph(&Control::GamepadButton(South), Some(GamepadBrand::Generic)).is_none());
    }
}

#[cfg(test)]
mod rendering_tests {
    use super::*;
    use crate::input::prompts::{Device, install};

    #[test]
    fn native_text_uses_the_active_glyph_face_alongside_the_default_font() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::asset::AssetPlugin::default(),
            bevy::text::TextPlugin,
            bevy::input::InputPlugin,
        ));
        install(&mut app);
        let pad = app.world_mut().spawn(Gamepad::default()).id();
        app.world_mut().resource_mut::<Prompts>().device = Device::Controller {
            entity: pad,
            brand: GamepadBrand::PlayStation,
        };
        let character = glyph(
            &Control::GamepadButton(GamepadButton::South),
            Some(GamepadBrand::PlayStation),
        )
        .unwrap();
        let label = app
            .world_mut()
            .spawn((
                Text::new(format!("Select {character}")),
                TextFont::default(),
            ))
            .id();
        app.update();
        assert!(app.world().resource::<Prompts>().glyphs);
        let expected = |app: &App, index: usize| {
            FontSource::list([
                FontSource::default(),
                FontSource::from(app.world().resource::<Fonts>().0[index].clone()),
            ])
        };
        assert_eq!(
            app.world().get::<TextFont>(label).unwrap().font,
            expected(&app, 2)
        );
        app.world_mut().resource_mut::<Prompts>().device = Device::Keyboard;
        let hint = app.world().resource::<Prompts>().select();
        app.world_mut().get_mut::<Text>(label).unwrap().0 = format!("Select {hint}");
        app.update();
        assert_eq!(
            app.world().get::<TextFont>(label).unwrap().font,
            expected(&app, 0)
        );
    }
}
