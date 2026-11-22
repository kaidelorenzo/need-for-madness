//! Local connection and loading feedback before a race exists.
use super::AuxiliaryHud;
use crate::{
    input::Prompts,
    race::{Race, RacePhase, RacePlugin, StartupStatus},
};
use bevy::{
    prelude::*,
    ui_widgets::{Activate, Button},
};

#[derive(Component)]
pub(crate) struct StartupOverlay;
#[derive(Component)]
struct Status;

pub(super) fn install(app: &mut App) {
    app.add_systems(Startup, spawn)
        .add_systems(Update, update.run_if(resource_exists::<RacePlugin>));
}
fn spawn(mut commands: Commands) {
    commands
        .spawn((
            StartupOverlay,
            AuxiliaryHud,
            Visibility::Hidden,
            GlobalZIndex(60),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.01, 0.015, 0.025, 0.9)),
        ))
        .with_children(|root| {
            root.spawn(Node {
                max_width: px(700),
                padding: UiRect::all(px(28)),
                flex_direction: FlexDirection::Column,
                row_gap: px(20),
                ..default()
            })
            .with_children(|panel| {
                panel.spawn((
                    Status,
                    Text::default(),
                    TextFont {
                        font_size: bevy::text::FontSize::Px(22.0),
                        ..default()
                    },
                ));
                panel
                    .spawn((
                        Button,
                        Node {
                            padding: UiRect::axes(px(16), px(10)),
                            ..default()
                        },
                        BackgroundColor(Color::srgb(0.13, 0.17, 0.23)),
                    ))
                    .with_child(Text::new("Back to menu"))
                    .observe(|_: On<Activate>, mut phase: ResMut<NextState<RacePhase>>| {
                        phase.set(RacePhase::Menu);
                    });
            });
        });
}
fn update(
    progress: (Res<State<RacePhase>>, Option<Res<StartupStatus>>),
    race: Option<Res<Race>>,
    launch: Res<RacePlugin>,
    prompts: Res<Prompts>,
    stage: Query<&Visibility, (With<super::StageVisual>, Without<StartupOverlay>)>,
    mut roots: Query<&mut Visibility, With<StartupOverlay>>,
    mut labels: Query<&mut Text, With<Status>>,
) {
    let (phase, status) = progress;
    // The menu keeps its final grid view until race presentation replaces it.
    // Local asset loading should leave that view unobstructed; errors still get
    // the actionable overlay, as do launches without an existing track view.
    let local_preview = matches!(launch.launch, nfm_config::LaunchMode::Offline { .. })
        && matches!(phase.get(), RacePhase::Preparing | RacePhase::Loading)
        && stage
            .iter()
            .any(|visibility| *visibility != Visibility::Hidden);
    let visible = race.is_none() && *phase.get() != RacePhase::Menu && !local_preview;
    for mut root in &mut roots {
        *root = if visible {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
    if !visible {
        return;
    }
    let message = match phase.get() {
        RacePhase::Failed => format!(
            "Unable to start race\n{}",
            status.as_ref().map_or("Startup failed", |s| s.0.as_str())
        ),
        RacePhase::Loading => "Loading track and cars...".into(),
        RacePhase::ReceivingSettings => status.as_ref().filter(|s| !s.0.is_empty()).map_or_else(
            || "Receiving race settings and content...".into(),
            |s| s.0.clone(),
        ),
        RacePhase::Menu | RacePhase::Preparing => "Preparing race...".into(),
        RacePhase::Synchronizing => "Synchronizing race...".into(),
        RacePhase::Racing => "Starting race...".into(),
        RacePhase::Connecting => status
            .as_ref()
            .filter(|s| !s.0.is_empty())
            .map_or_else(|| "Connecting...".into(), |s| s.0.clone()),
    };
    let address = match launch.launch {
        nfm_config::LaunchMode::AuthoritativeJoin { server } => format!("\nServer: {server}"),
        _ => String::new(),
    };
    for mut label in &mut labels {
        label.set_if_neq(Text::new(format!(
            "{message}{address}\n\n{}: back to menu",
            prompts.back()
        )));
    }
}
