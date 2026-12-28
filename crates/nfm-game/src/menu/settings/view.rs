use super::{
    Panel, Preference, Store, Values,
    hdr::{Request, Transition},
};
use crate::menu::{navigation::Control, theme::Theme};
use bevy::{
    camera::Hdr, input_focus::InputFocus, picking::hover::Hovered, prelude::*,
    window::PrimaryWindow,
};
#[derive(Component)]
pub(super) struct Root;
#[derive(Component)]
pub(super) struct Status;
#[derive(Component)]
pub(super) struct Applying;
#[derive(Component)]
pub(super) struct Spinner;
#[derive(Component)]
pub(super) struct SettingsText;
#[derive(Component)]
pub(super) struct DefaultDetails;
fn text(value: &str, size: f32) -> impl Bundle {
    (
        SettingsText,
        Text::new(value),
        TextFont {
            font_size: bevy::text::FontSize::Px(size),
            ..default()
        },
    )
}

type SettingsBackgrounds = Or<(With<Root>, With<Applying>, With<Spinner>)>;

pub(super) fn style(
    theme: Res<Theme>,
    mut backgrounds: Query<(&mut BackgroundColor, Has<Spinner>), SettingsBackgrounds>,
    mut text: Query<&mut TextColor, With<SettingsText>>,
) {
    let colors = theme.palette();
    for (mut color, spinner) in &mut backgrounds {
        let value = if spinner { colors.accent } else { colors.panel };
        color.set_if_neq(BackgroundColor(value));
    }
    for mut color in &mut text {
        color.set_if_neq(TextColor(colors.text));
    }
}

pub(super) fn spawn(mut commands: Commands) {
    commands
        .spawn((
            Applying,
            crate::presentation::AuxiliaryHud,
            Visibility::Hidden,
            GlobalZIndex(61),
            Node {
                width: percent(100),
                height: percent(100),
                position_type: PositionType::Absolute,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                flex_direction: FlexDirection::Column,
                row_gap: px(20),
                ..default()
            },
            BackgroundColor(Color::srgb(0.015, 0.02, 0.03)),
        ))
        .with_children(|root| {
            root.spawn((
                Spinner,
                Node {
                    width: px(25),
                    height: px(4),
                    ..default()
                },
                BackgroundColor(Color::srgb(1.0, 0.78, 0.23)),
            ));
            root.spawn(text("Applying graphics settings…", 24.0));
        });
    commands
        .spawn((
            Root,
            crate::presentation::AuxiliaryHud,
            Visibility::Hidden,
            GlobalZIndex(60),
            Node {
                width: percent(100),
                height: percent(100),
                position_type: PositionType::Absolute,
                align_items: AlignItems::FlexStart,
                justify_content: JustifyContent::FlexStart,
                padding: UiRect::all(px(28)),
                ..default()
            },
            BackgroundColor(Color::srgb(0.015, 0.02, 0.03)),
        ))
        .with_children(|root| {
            root.spawn(Node {
                width: percent(55),
                padding: UiRect::all(px(28)),
                flex_direction: FlexDirection::Column,
                row_gap: px(18),
                ..default()
            })
            .with_children(|panel| {
                panel.spawn(text("SETTINGS", 30.0));
                panel.spawn((Status, text("", 16.0)));
                panel.spawn((DefaultDetails, text("", 18.0)));
                panel.spawn(text(
                    "Render resolution, HDR and MSAA apply when you close Settings. Simulation settings are defaults for new races.",
                    16.0,
                ));
            });
        });
}

pub(super) fn details(
    panel: Res<Panel>,
    values: Res<Values>,
    focus: Res<InputFocus>,
    controls: Query<(&Control, &Hovered)>,
    mut details: Query<&mut Text, With<DefaultDetails>>,
) {
    if !panel.open {
        return;
    }
    let control = controls
        .iter()
        .find(|(_, hovered)| hovered.get())
        .or_else(|| focus.get().and_then(|entity| controls.get(entity).ok()));
    let preference = control.and_then(|(control, _)| Preference::from_intent(control.intent));
    let message = preference.map_or_else(String::new, |preference| {
        let defaults = Values::new(nfm_config::Settings::default());
        let status = if preference.modified(&values, &defaults) {
            "Modified"
        } else {
            "At default"
        };
        format!(
            "{status} · Default value\n{}",
            preference.default_label(&defaults)
        )
    });
    for mut details in &mut details {
        details.set_if_neq(Text::new(message.clone()));
    }
}
pub(super) fn update(
    panel: Res<Panel>,
    store: Res<Store>,
    state: (Option<Res<Transition>>, Res<Time<Real>>),
    mut roots: Query<&mut Visibility, With<Root>>,
    mut applying: Query<&mut Visibility, (With<Applying>, Without<Root>)>,
    mut spinners: Query<&mut UiTransform, With<Spinner>>,
    mut status: Query<&mut Text, With<Status>>,
) {
    let (transition, time) = state;
    let show_cover =
        panel.closing || !panel.open && transition.as_deref().is_some_and(Transition::active);
    for mut root in &mut roots {
        root.set_if_neq(if panel.open && !panel.closing {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    for mut visibility in &mut applying {
        visibility.set_if_neq(if show_cover {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    if show_cover {
        for mut transform in &mut spinners {
            transform.rotation = Rot2::radians(time.elapsed_secs() * 8.0);
        }
    }
    if !panel.open {
        return;
    }
    for mut status in &mut status {
        let message = if transition
            .as_ref()
            .and_then(|transition| transition.request.as_ref())
            .is_some_and(|request| !request.configured())
        {
            "Applying graphics settings…".into()
        } else if store.saving() {
            "Saving preferences...".into()
        } else if let Some(error) = &store.error {
            format!("Menu settings could not be saved or loaded: {error}")
        } else if store.persistent() {
            "Preferences are saved in menu.toml.".into()
        } else {
            "Preferences last for this session; the settings file is unavailable.".into()
        };
        status.set_if_neq(Text::new(message));
    }
}
pub(super) fn apply(
    values: Res<Values>,
    panel: Res<Panel>,
    rendering: Option<ResMut<crate::presentation::RenderingSettings>>,
    mut transition: Option<ResMut<Transition>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut commands: Commands,
    mut cameras: Query<(Entity, Has<Hdr>, &mut Msaa), With<crate::presentation::RaceCamera>>,
) {
    if panel.open && !panel.closing
        || !values.is_changed()
            && !panel.is_changed()
            && transition
                .as_ref()
                .is_none_or(|transition| !transition.active())
    {
        return;
    }
    let Ok((entity, hdr, mut msaa)) = cameras.single_mut() else {
        return;
    };
    let requested = values.display.hdr;
    let samples = crate::presentation::multisampling(values.display.msaa);
    if let Some(transition) = transition.as_deref_mut() {
        let size = windows
            .single()
            .ok()
            .map(Window::physical_size)
            .filter(|size| size.min_element() > 0);
        if transition.request.as_ref().is_some_and(Request::expired) {
            warn!(
                "Timed out preparing graphics settings. Applying them through the normal renderer."
            );
            transition.clear();
        } else if let Some(size) = size {
            let recovering = transition.active();
            if let Some(request) = transition
                .request
                .as_ref()
                .filter(|request| request.matches_display(&values.display, size))
            {
                if request.finished() {
                    transition.clear();
                } else {
                    transition.warm_scene =
                        request.configured() && (panel.warm_scene || !panel.open);
                    if !request.allocated() {
                        return;
                    }
                }
            } else if recovering || panel.closing && (hdr != requested || *msaa != samples) {
                transition.request = Some(Request::scene(&values.display, size));
                transition.warm_scene = false;
                return;
            }
        } else if transition.active() {
            return;
        }
    }
    if hdr != requested || *msaa != samples {
        commands
            .entity(entity)
            .insert(crate::presentation::shadow_filter(requested, samples));
    }
    msaa.set_if_neq(samples);
    if hdr != requested {
        if requested {
            commands.entity(entity).insert(Hdr);
        } else {
            commands.entity(entity).remove::<Hdr>();
        }
    }
    if let Some(mut rendering) = rendering {
        rendering.set_if_neq(crate::presentation::RenderingSettings::new(
            requested,
            values.display.msaa,
        ));
    }
}
