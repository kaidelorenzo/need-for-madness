use super::{
    Panel, Store, Values,
    hdr::{Request, Transition},
};
use bevy::{camera::Hdr, prelude::*, window::PrimaryWindow};
#[derive(Component)]
pub(super) struct Root;
#[derive(Component)]
pub(super) struct Status;
#[derive(Component)]
pub(super) struct Applying;
#[derive(Component)]
pub(super) struct Spinner;
fn text(value: &str, size: f32) -> impl Bundle {
    (
        Text::new(value),
        TextFont {
            font_size: bevy::text::FontSize::Px(size),
            ..default()
        },
    )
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
                panel.spawn(text(
                    "HDR applies when you close Settings. Simulation settings are defaults for new races.",
                    16.0,
                ));
            });
        });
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
    let show_cover = panel.closing
        || !panel.open
            && transition
                .as_ref()
                .is_some_and(|transition| transition.needs_cover());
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
    if !values.is_changed()
        && !panel.is_changed()
        && transition
            .as_ref()
            .is_none_or(|transition| transition.request.is_none())
    {
        return;
    }
    let requested = values.display.hdr;
    let samples = crate::presentation::multisampling(values.display.msaa);
    let mut actual = requested;
    for (entity, hdr, mut msaa) in &mut cameras {
        // Record every edit in the preferences. Activate the final choice
        // on Back so reversing a selection never rebuilds the render targets.
        let editing = panel.open
            && !panel.closing
            && transition
                .as_ref()
                .is_none_or(|transition| transition.early_release);
        let requested = if editing {
            transition
                .as_ref()
                .and_then(|transition| transition.request.as_ref())
                .map_or(hdr, |request| request.hdr)
        } else {
            requested
        };
        let mut desired = requested;
        if let Some(transition) = transition.as_deref_mut()
            && let Ok(window) = windows.single()
        {
            let size = window.physical_size();
            let recovering = transition.needs_cover();
            let ready = transition.request.as_ref().is_some_and(|request| {
                request.targets(requested, size, samples) && request.configured()
            });
            transition.warm_scene = ready && (panel.warm_scene || !panel.open && recovering);
            if let Some(request) = transition
                .request
                .as_ref()
                .filter(|request| request.targets(requested, size, samples))
            {
                if request.finished() || !panel.open && !recovering && request.configured() {
                    transition.release_cover();
                    transition.request = None;
                } else if !request.allocated() {
                    desired = hdr;
                }
            } else if hdr != requested
                || recovering
                || transition.early_release && transition.request.is_some()
            {
                // An older extraction may already have retired the scene even
                // when the latest choice returns to its original HDR setting.
                transition.request = Some(Request::new(requested, size, samples));
                desired = hdr;
            } else if transition.request.is_some() {
                transition.request = None;
            }
        }
        actual = desired;
        msaa.set_if_neq(samples);
        if hdr != desired {
            if desired {
                commands.entity(entity).insert(Hdr);
            } else {
                commands.entity(entity).remove::<Hdr>();
            }
        }
    }
    if let Some(mut rendering) = rendering {
        rendering.set_if_neq(crate::presentation::RenderingSettings::new(
            actual,
            values.display.msaa,
        ));
    }
}
