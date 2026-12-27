//! Menu actions are shared by native Bevy buttons, keyboard, and controllers.
use super::{
    Action, Page,
    campaign::Campaigns,
    network::{Choice, NetworkMenu},
    settings,
    theme::Theme,
};
use bevy::{
    input_focus::{
        FocusCause, FocusGained, InputFocus, InputFocusPlugin,
        directional_navigation::{DirectionalNavigationMap, DirectionalNavigationPlugin},
        tab_navigation::TabIndex,
    },
    math::CompassOctant,
    picking::hover::Hovered,
    prelude::*,
    ui::{InteractionDisabled, Pressed},
    ui_widgets::{Activate, Button, ButtonPlugin, ScrollArea, ScrollAreaPlugin, ScrollIntoView},
};
use std::collections::HashSet;
mod screens;
mod settings_controls;
use screens::{Context, Spec, View};
use settings_controls::SettingsControls;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Intent {
    Menu(Action),
    Choose(Choice),
    Settings,
    Setting(settings::Row, bool),
    CloseSettings,
    Entry,
    Pause(crate::race::PauseChoice),
    PauseBack,
}
#[derive(Component)]
struct Root;
#[derive(Component)]
pub(super) struct Control {
    pub intent: Intent,
    view: View,
    pub enabled: bool,
    pub back: bool,
}
#[derive(Message)]
pub(super) struct Press(pub Entity);
#[derive(Resource, Default)]
struct Layout {
    view: Option<View>,
    specs: Vec<Spec>,
}

pub(super) fn install(app: &mut App) {
    crate::clipboard::install(app);
    super::text_entry::install(app);
    if !app.is_plugin_added::<InputFocusPlugin>() {
        app.add_plugins(InputFocusPlugin);
    }
    if !app.is_plugin_added::<ButtonPlugin>() {
        app.add_plugins(ButtonPlugin);
    }
    if !app.is_plugin_added::<ScrollAreaPlugin>() {
        app.add_plugins(ScrollAreaPlugin);
    }
    app.add_observer(|event: On<FocusGained>, mut commands: Commands| {
        commands.trigger(ScrollIntoView {
            entity: event.entity,
        });
    });
    app.add_plugins(DirectionalNavigationPlugin)
        .init_resource::<Layout>()
        .add_message::<Press>()
        .add_observer(activated)
        .add_systems(Startup, spawn)
        .add_systems(
            Update,
            (super::input::read, dispatch)
                .chain()
                .after(crate::race::handle_controls)
                .before(super::actions::apply)
                .before(settings::input),
        )
        .add_systems(
            Update,
            (super::theme::apply, sync, style, entry_style, captions)
                .chain()
                .after(super::actions::apply)
                .after(settings::input)
                .before(super::ui::update),
        );
}
fn spawn(mut commands: Commands, values: Res<settings::Values>) {
    spawn_root(&mut commands).insert(Root);
    let settings = SettingsControls::spawn(&mut commands, &values);
    commands.insert_resource(settings);
}

fn spawn_root<'a>(commands: &'a mut Commands) -> EntityCommands<'a> {
    commands.spawn((
        ScrollArea,
        crate::presentation::AuxiliaryHud,
        GlobalZIndex(80),
        Node {
            position_type: PositionType::Absolute,
            right: px(28),
            top: px(72),
            bottom: px(crate::display::STATUS_HUD_CLEARANCE),
            // Leave room for activation hints without wrapping the focused label.
            width: px(340),
            flex_direction: FlexDirection::Column,
            row_gap: px(4),
            overflow: Overflow::scroll_y(),
            ..default()
        },
    ))
}
fn activated(event: On<Activate>, mut presses: MessageWriter<Press>) {
    presses.write(Press(event.entity));
}

#[derive(bevy::ecs::system::SystemParam)]
struct Roots<'w, 's> {
    main: Single<'w, 's, Entity, With<Root>>,
    settings: ResMut<'w, SettingsControls>,
    players: Option<Single<'w, 's, Entity, With<super::ui::PlayerList>>>,
    captions: Query<'w, 's, (Entity, &'static Caption)>,
}

fn sync(
    mut commands: Commands,
    context: Context,
    mut layout: ResMut<Layout>,
    roots: Roots,
    controls: Query<(Entity, &Control)>,
    mut focus: ResMut<InputFocus>,
    mut map: ResMut<DirectionalNavigationMap>,
) {
    let Roots {
        main: root,
        mut settings,
        players,
        captions,
    } = roots;
    let view = context.view();
    let specs = context.specs();
    if layout.view == view && layout.specs == specs {
        return;
    }
    let entering_settings = view == Some(View::Settings) && layout.view != view;
    // Keep focused controls in place when their labels change.
    if let Some(view) = view
        && layout.view == Some(view)
    {
        if view == View::Settings {
            settings.update(&mut commands, &specs, &captions);
            layout.specs = specs;
            return;
        }
        if matches!(view, View::Screen(page) if page.accepts_text() || page == Page::OpponentPool) {
            refresh_controls(&mut commands, &specs, &controls, &captions, &mut map, view);
            layout.specs = specs;
            return;
        }
    }
    if layout.view == Some(View::Settings) {
        settings.hide(&mut commands);
    }
    // Retain focus for updates inside this screen, never across screen entries.
    let same_screen_focus = (layout.view == view)
        .then(|| {
            focus
                .get()
                .and_then(|entity| controls.get(entity).ok())
                .map(|(_, control)| control.intent)
        })
        .flatten();
    commands.entity(*root).despawn_children();
    if let Some(players) = players.as_deref() {
        commands.entity(*players).despawn_children();
    }
    map.neighbors.clear();
    let mut entities = Vec::new();
    let mut desired = None;
    // Focus the verification action when it appears on the connecting screen.
    #[cfg(target_os = "windows")]
    let same_screen_focus = if matches!(
        specs.first().map(|s| s.intent),
        Some(Intent::Menu(Action::ApprovePairing(_)))
    ) {
        None
    } else {
        same_screen_focus
    };
    let preferred = same_screen_focus.or(match view {
        Some(View::Screen(Page::Timing(settings::Timing::Planning)))
            if context.values.ai_planning_interval_ticks.is_some() =>
        {
            Some(Intent::Entry)
        }
        Some(View::Screen(Page::Tracks | Page::Cars | Page::Lobby)) => {
            Some(Intent::Menu(Action::Confirm))
        }
        _ => None,
    });
    if entering_settings {
        entities = settings.show(&mut commands, &specs, &captions);
    } else if let Some(view) = view {
        for (index, spec) in specs.iter().enumerate() {
            let entry = spec.intent == Intent::Entry;
            if entry {
                entry_label(&mut commands, *root, &context);
            }
            let Some(parent) =
                player_parent(&mut commands, *root, players.as_deref().copied(), spec)
            else {
                continue;
            };
            let entity = spawn_control(&mut commands, parent, index, spec, view);
            if spec.enabled {
                entities.push(entity);
                if preferred == Some(spec.intent) {
                    desired = Some(entity);
                }
            }
        }
    }
    map.add_looping_edges(&entities, CompassOctant::South);
    map.add_looping_edges(&entities, CompassOctant::East);
    if let Some(entity) = desired.or_else(|| entities.first().copied()) {
        focus.set(entity, FocusCause::Navigated);
    } else if focus.get().is_some_and(|e| controls.contains(e)) {
        focus.clear();
    }
    layout.view = view;
    layout.specs = specs;
}

fn refresh_controls(
    commands: &mut Commands,
    specs: &[Spec],
    controls: &Query<(Entity, &Control)>,
    captions: &Query<(Entity, &Caption)>,
    map: &mut DirectionalNavigationMap,
    view: View,
) {
    map.neighbors.clear();
    let mut enabled = Vec::new();
    for spec in specs {
        let Some((entity, _)) = controls.iter().find(|(_, c)| c.intent == spec.intent) else {
            continue;
        };
        commands.entity(entity).insert(Control {
            intent: spec.intent,
            view,
            enabled: spec.enabled,
            back: spec.back,
        });
        if spec.enabled {
            enabled.push(entity);
            commands.entity(entity).remove::<InteractionDisabled>();
        } else {
            commands.entity(entity).insert(InteractionDisabled);
        }
        refresh_caption(commands, captions, entity, spec);
    }
    map.add_looping_edges(&enabled, CompassOctant::South);
    map.add_looping_edges(&enabled, CompassOctant::East);
}

fn refresh_caption(
    commands: &mut Commands,
    captions: &Query<(Entity, &Caption)>,
    entity: Entity,
    spec: &Spec,
) {
    for (label, caption) in captions
        .iter()
        .filter(|(_, caption)| caption.button == entity)
    {
        commands.entity(label).insert(Caption {
            label: spec.label.clone(),
            intent: caption.intent,
            back: caption.back,
            button: entity,
        });
    }
}

fn player_parent(
    commands: &mut Commands,
    root: Entity,
    players: Option<Entity>,
    spec: &Spec,
) -> Option<Entity> {
    let Some(label) = &spec.player else {
        return Some(root);
    };
    let parent = players?;
    let row = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: px(12),
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    commands.spawn((
        Text::new(label),
        super::theme::text(Color::WHITE),
        TextFont {
            font_size: bevy::text::FontSize::Px(18.0),
            ..default()
        },
        Node {
            flex_grow: 1.0,
            ..default()
        },
        ChildOf(row),
    ));
    spec.enabled.then_some(row)
}
fn spawn_control(
    commands: &mut Commands,
    parent: Entity,
    index: usize,
    spec: &Spec,
    view: View,
) -> Entity {
    let entry = spec.intent == Intent::Entry;
    let mut button = commands.spawn((
        Control {
            intent: spec.intent,
            view,
            enabled: spec.enabled,
            back: spec.back,
        },
        TabIndex(i32::try_from(index).expect("small menu")),
        Hovered::default(),
        Node {
            min_height: px(28),
            flex_shrink: 0.0,
            padding: UiRect::axes(px(12), px(4)),
            align_items: AlignItems::Center,
            border: UiRect::all(px(if entry { 1.0 } else { 0.0 })),
            border_radius: BorderRadius::all(px(if entry { 2.0 } else { 5.0 })),
            ..default()
        },
        BackgroundColor(Color::srgb(0.07, 0.09, 0.13)),
        BorderColor::all(Color::srgb(0.35, 0.4, 0.48)),
        ChildOf(parent),
    ));
    if spec.intent != Intent::Entry {
        button.insert(Button);
    }
    if !spec.enabled {
        button.insert(InteractionDisabled);
    }
    if entry {
        let View::Screen(page) = view else {
            unreachable!("text fields belong to menu screens");
        };
        let mut text = bevy::text::EditableText::new(&spec.label);
        if matches!(page, Page::Paint | Page::Timing(_)) {
            text.queue_edit(bevy::text::TextEdit::SelectAll);
        }
        button.insert((
            bevy::ui_widgets::TextInput,
            bevy::text::EditableText {
                max_characters: Some(super::text_entry::limit(page)),
                allow_newlines: false,
                visible_lines: Some(1.0),
                visible_width: Some(22.0),
                ..text
            },
            super::text_entry::Field(spec.label.clone()),
            bevy::text::TextCursorStyle::default(),
            TextLayout::no_wrap(),
            TextFont {
                font_size: bevy::text::FontSize::Px(15.0),
                ..default()
            },
        ));
        return button.id();
    }
    button.with_child((
        Caption {
            label: spec.label.clone(),
            intent: spec.intent,
            back: spec.back,
            button: button.id(),
        },
        Text::new(&spec.label),
        TextFont::from_font_size(CAPTION_SIZE),
    ));
    button.id()
}

fn entry_label(commands: &mut Commands, root: Entity, context: &Context) {
    let label = match context.page.as_deref() {
        Some(Page::Nickname) => "Nickname",
        Some(Page::Timing(timing)) => timing.entry_label(),
        Some(Page::Paint) => "RGB color (#RRGGBB)",
        Some(Page::RoomKey) => "Room key",
        _ if context
            .network
            .as_ref()
            .is_some_and(|n| n.choice == Choice::Server) =>
        {
            "Server address"
        }
        _ => "Host address",
    };
    commands.spawn((
        Text::new(label),
        TextFont {
            font_size: bevy::text::FontSize::Px(14.0),
            ..default()
        },
        super::theme::text(Color::srgb(0.75, 0.79, 0.85)),
        super::theme::panel(Color::srgba(0.02, 0.03, 0.05, 0.92)),
        Node {
            padding: UiRect::axes(px(12), px(4)),
            ..default()
        },
        ChildOf(root),
    ));
}

pub(super) fn dispatch(
    mut presses: MessageReader<Press>,
    controls: Query<&Control>,
    menu: (Option<Res<Page>>, Res<Campaigns>, Res<crate::race::RaceUi>),
    mut network: Option<ResMut<NetworkMenu>>,
    mut actions: MessageWriter<Action>,
    mut panel: ResMut<settings::Panel>,
    (mut changes, mut pause, event_loop): (
        MessageWriter<settings::Change>,
        MessageWriter<crate::race::PauseAction>,
        Option<Res<bevy::winit::EventLoopProxyWrapper>>,
    ),
) {
    if panel.closing {
        presses.clear();
        return;
    }
    let mut seen = HashSet::new();
    for Press(entity) in presses.read() {
        if !seen.insert(*entity) {
            continue;
        }
        let Ok(control) = controls.get(*entity) else {
            continue;
        };
        let view = View::active(
            menu.0.as_deref().copied(),
            panel.open,
            menu.1.reset.is_some(),
            &menu.2,
        );
        if !control.enabled || Some(control.view) != view {
            continue;
        }
        match control.intent {
            Intent::Menu(action) => {
                actions.write(action);
            }
            Intent::Choose(choice) => {
                if let Some(network) = network.as_deref_mut() {
                    network.choice = choice;
                    actions.write(Action::Confirm);
                }
            }
            Intent::Settings => panel.show(),
            Intent::Setting(row, next) => {
                changes.write(settings::Change::Adjust(row, next));
            }
            Intent::CloseSettings => {
                changes.write(settings::Change::Back);
            }
            intent @ (Intent::Pause(_) | Intent::PauseBack) => {
                let action = match intent {
                    Intent::Pause(choice) => crate::race::PauseAction::Choose(choice),
                    _ => crate::race::PauseAction::Back,
                };
                pause.write(action);
                // Race controls consume this at the next PreUpdate. Wake the
                // paused event loop so that update need not wait for its timer.
                if let Some(event_loop) = &event_loop {
                    let _ = event_loop.send_event(bevy::winit::WinitUserEvent::WakeUp);
                }
            }
            Intent::Entry => {
                if menu.0.as_deref() != Some(&Page::Paint) {
                    actions.write(Action::Confirm);
                }
            }
        }
    }
}
#[derive(Component)]
struct Caption {
    label: String,
    intent: Intent,
    back: bool,
    button: Entity,
}
pub(crate) const CAPTION_SIZE: f32 = 15.0;

fn captions(
    prompts: Res<crate::input::Prompts>,
    focus: Res<InputFocus>,
    theme: Res<Theme>,
    controls: Query<&Control>,
    mut labels: Query<(&Caption, &mut Text, &mut TextColor)>,
    layout: Res<Layout>,
    settings: Res<SettingsControls>,
) {
    use crate::input::PromptAction;
    let prepared_focus = (layout.view != Some(View::Settings))
        .then(|| settings.initial_focus())
        .flatten();
    for (caption, mut text, mut color) in &mut labels {
        if let Ok(control) = controls.get(caption.button) {
            let colors = theme.palette();
            color.set_if_neq(TextColor(if control.enabled {
                colors.text
            } else {
                colors.disabled_text
            }));
        }
        let hint = match caption.intent {
            Intent::Menu(Action::Previous) => Some(PromptAction::Previous),
            Intent::Menu(Action::Next) => Some(PromptAction::Next),
            _ if caption.back => Some(PromptAction::Back),
            _ if focus.get() == Some(caption.button) || prepared_focus == Some(caption.button) => {
                Some(PromptAction::Select)
            }
            _ => None,
        };
        text.set_if_neq(Text::new(hint.map_or_else(
            || caption.label.clone(),
            |action| format!("{} {}", caption.label, prompts.badge(action)),
        )));
    }
}
fn style(
    focus: Res<InputFocus>,
    theme: Res<Theme>,
    mut controls: Query<(
        Entity,
        &Control,
        &Hovered,
        Has<Pressed>,
        &mut BackgroundColor,
    )>,
) {
    for (entity, control, hovered, pressed, mut color) in &mut controls {
        if control.intent == Intent::Entry {
            continue;
        }
        let colors = theme.palette();
        let color_value = if !control.enabled {
            colors.disabled
        } else if pressed {
            colors.pressed
        } else if focus.get() == Some(entity) {
            colors.focused
        } else if hovered.get() {
            colors.hovered
        } else {
            colors.button
        };
        color.set_if_neq(BackgroundColor(color_value));
    }
}

type EntryStyle<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut BackgroundColor,
        &'static mut BorderColor,
        &'static mut TextColor,
        &'static mut bevy::text::TextCursorStyle,
    ),
    With<super::text_entry::Field>,
>;
fn entry_style(focus: Res<InputFocus>, theme: Res<Theme>, mut controls: EntryStyle) {
    let ink = theme.palette().text;
    for (entity, mut background, mut border, mut text, mut cursor) in &mut controls {
        background.set_if_neq(BackgroundColor(
            theme.surface(Color::srgb(0.02, 0.03, 0.05)),
        ));
        text.set_if_neq(TextColor(ink));
        cursor.set_if_neq(bevy::text::TextCursorStyle {
            color: ink,
            selected_text_color: Some(Color::BLACK),
            ..default()
        });
        border.set_if_neq(BorderColor::all(
            match (*theme, focus.get() == Some(entity)) {
                (Theme::Light, true) => Color::srgb(0.06, 0.28, 0.60),
                (Theme::Dark, true) => Color::srgb(0.55, 0.75, 1.0),
                (_, false) => Color::srgb(0.35, 0.4, 0.48),
            },
        ));
    }
}
