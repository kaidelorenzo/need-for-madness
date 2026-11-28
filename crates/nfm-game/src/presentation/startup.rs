//! Local connection and loading feedback before a race exists.
pub(super) mod glyphs;

use super::{AuxiliaryHud, GridHandoff};
use crate::{
    input::Prompts,
    race::{Race, RacePhase, RacePlugin, StartupStatus},
};
use bevy::{
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderApp, RenderSystems,
        render_resource::{CachedPipelineState, PipelineCache},
    },
    ui_widgets::{Activate, Button},
};
use std::{
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

#[derive(Resource)]
pub(crate) struct WaitForRenderer;

/// One startup attempt owns one acknowledgement, including across cancellation.
#[derive(Resource, Clone)]
pub(crate) struct PendingPresentation {
    result: Arc<OnceLock<Result<(), String>>>,
    since: Instant,
}

impl Default for PendingPresentation {
    fn default() -> Self {
        Self {
            result: Arc::default(),
            since: Instant::now(),
        }
    }
}

impl PendingPresentation {
    pub(crate) fn ready(&self) -> bool {
        self.result.get().is_some_and(Result::is_ok)
    }

    pub(crate) fn error(&self) -> Option<String> {
        match self.result.get() {
            Some(result) => result.as_ref().err().cloned(),
            None if self.since.elapsed() >= Duration::from_secs(30) => {
                Some("Timed out preparing race graphics".into())
            }
            None => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn complete_for_test(&self, result: Result<(), String>) {
        self.result.set(result).unwrap();
    }
}

#[derive(Resource)]
struct RenderPreparation {
    pending: PendingPresentation,
    first_pipeline: usize,
}

fn extract_preparation(
    mut commands: Commands,
    pending: Extract<Option<Res<PendingPresentation>>>,
    previous: Option<Res<RenderPreparation>>,
    cache: Option<Res<PipelineCache>>,
) {
    match pending.as_ref() {
        Some(pending)
            if previous
                .as_ref()
                .is_none_or(|previous| !Arc::ptr_eq(&previous.pending.result, &pending.result)) =>
        {
            commands.insert_resource(RenderPreparation {
                pending: (**pending).clone(),
                first_pipeline: cache.as_ref().map_or(0, |cache| cache.pipelines().count()),
            });
        }
        None if previous.is_some() => commands.remove_resource::<RenderPreparation>(),
        _ => {}
    }
}

fn finish_preparation(cache: Res<PipelineCache>, preparation: Res<RenderPreparation>) {
    if preparation.pending.result.get().is_some() || cache.waiting_pipelines().next().is_some() {
        return;
    }
    let failure = cache
        .pipelines()
        .skip(preparation.first_pipeline)
        .find_map(|pipeline| match &pipeline.state {
            CachedPipelineState::Err(error) => {
                Some(format!("Could not prepare race graphics: {error}"))
            }
            _ => None,
        });
    if failure.is_none() {
        debug!(
            load_ms = preparation.pending.since.elapsed().as_secs_f64() * 1000.0,
            "race graphics ready"
        );
    }
    let _ = preparation.pending.result.set(failure.map_or(Ok(()), Err));
}

#[derive(Component)]
pub(crate) struct StartupOverlay;
#[derive(Component)]
struct Status;

pub(super) fn install(app: &mut App) {
    glyphs::install(app);
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render
            .add_systems(ExtractSchedule, extract_preparation)
            .add_systems(
                Render,
                finish_preparation
                    .after(RenderSystems::Render)
                    .run_if(resource_exists::<RenderPreparation>),
            );
        app.insert_resource(WaitForRenderer);
    }
    app.add_systems(Startup, spawn).add_systems(
        Update,
        update
            .after(crate::race::RaceSystems::Load)
            .after(super::setup)
            .run_if(resource_exists::<RacePlugin>),
    );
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
            BackgroundColor(Color::srgb(0.01, 0.015, 0.025)),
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
    phase: Res<State<RacePhase>>,
    (status, presentation): (Option<Res<StartupStatus>>, Option<Res<PendingPresentation>>),
    (race, grid): (Option<Res<Race>>, Option<Res<GridHandoff>>),
    launch: Res<RacePlugin>,
    prompts: Res<Prompts>,
    mut roots: Query<&mut Visibility, With<StartupOverlay>>,
    mut labels: Query<&mut Text, With<Status>>,
) {
    let preparing_graphics = presentation
        .as_ref()
        .is_some_and(|presentation| !presentation.ready() || *phase.get() == RacePhase::Loading);
    let visible = *phase.get() != RacePhase::Menu
        && (race.is_none() || preparing_graphics)
        && (grid.is_none() || *phase.get() == RacePhase::Failed);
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
            race.as_ref()
                .and_then(|race| race.error.as_deref())
                .or_else(|| status
                    .as_ref()
                    .map(|status| status.0.as_str())
                    .filter(|text| !text.is_empty()))
                .unwrap_or("Startup failed")
        ),
        RacePhase::Loading if preparing_graphics => "Preparing race graphics...".into(),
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
