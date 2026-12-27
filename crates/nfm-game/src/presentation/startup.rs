//! Local connection and loading feedback before a race exists.
pub(super) mod glyphs;
mod warmup;

use super::{AuxiliaryHud, GridHandoff, PreviewGround};
use crate::{
    input::Prompts,
    race::{Race, RacePhase, RacePlugin, StartupStatus},
};
use bevy::{
    camera::{CameraOutputMode, NormalizedRenderTarget, visibility::RenderLayers},
    core_pipeline::{
        Core3d, Core3dSystems,
        blit::{BlitPipeline, BlitPipelineKey},
        core_3d::Transparent3d,
    },
    ecs::entity::ContainsEntity,
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderApp, RenderSystems,
        camera::ExtractedCamera,
        render_phase::ViewSortedRenderPhases,
        render_resource::{CachedPipelineState, PipelineCache, SpecializedRenderPipelines},
        renderer::{RenderGraph, RenderGraphSystems},
        sync_world::MainEntity,
        view::{
            ExtractedView, ExtractedWindow, ResolvedCompositingSpace, ViewTarget,
            prepare_view_targets, prepare_windows,
        },
    },
    ui_widgets::{Activate, Button},
};
use std::{
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

#[derive(Resource)]
pub(crate) struct WaitForRenderer;

#[derive(Resource)]
pub(crate) struct WaitForPreviewRenderer;

#[derive(Resource)]
pub(crate) struct PreviewGraphics(pub PendingPresentation, pub Entity);

/// One startup attempt owns one acknowledgement, including across cancellation.
#[derive(Resource, Clone)]
pub(crate) struct PendingPresentation {
    result: Arc<OnceLock<Result<(), String>>>,
    since: Instant,
    progress: Arc<Mutex<PipelineProgress>>,
}

#[derive(Default)]
struct PipelineProgress {
    completed: usize,
    waiting: usize,
    last_progress: Option<Instant>,
}

impl PipelineProgress {
    // A cold DX12 shader queue can take more than 30 seconds. Only extend
    // the deadline when more pipelines finish, never just for another frame.
    fn observe(&mut self, completed: usize, waiting: usize, now: Instant) -> bool {
        self.waiting = waiting;
        if self.last_progress.is_none() || completed > self.completed {
            self.completed = completed;
            self.last_progress = Some(now);
            true
        } else {
            false
        }
    }

    fn stalled(&self, fallback: Option<Instant>, now: Instant) -> bool {
        self.last_progress
            .or(fallback)
            .is_some_and(|last| now.saturating_duration_since(last) >= Duration::from_secs(30))
    }
}

impl Default for PendingPresentation {
    fn default() -> Self {
        Self {
            result: Arc::default(),
            since: Instant::now(),
            progress: Arc::default(),
        }
    }
}

impl PendingPresentation {
    pub(crate) fn loading_text(&self, fallback: &str) -> String {
        let waiting = self.progress.lock().unwrap().waiting;
        if waiting == 0 || self.result.get().is_some() {
            fallback.to_owned()
        } else {
            format!("Preparing graphics... {waiting} pending")
        }
    }

    pub(crate) fn ready(&self) -> bool {
        self.result.get().is_some_and(Result::is_ok)
    }

    pub(crate) fn error(&self) -> Option<String> {
        match self.result.get() {
            Some(result) => result.as_ref().err().cloned(),
            None if self
                .progress
                .lock()
                .unwrap()
                .stalled(Some(self.since), Instant::now()) =>
            {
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

impl PreviewGraphics {
    pub(crate) fn error(&self) -> Option<String> {
        match self.0.result.get() {
            Some(result) => result.as_ref().err().cloned(),
            None if self
                .0
                .progress
                .lock()
                .unwrap()
                .stalled(None, Instant::now()) =>
            {
                Some("Timed out preparing track preview graphics".into())
            }
            None => None,
        }
    }
}

#[derive(Resource)]
struct RenderPreparation {
    pending: PendingPresentation,
    first_pipeline: usize,
    preview: bool,
    preview_ground: Option<Entity>,
}

#[derive(Resource, Default)]
struct CoveredPreviewDraw {
    skip_scene: bool,
    skipped_frames: u32,
}

fn choose_covered_preview_draw(
    mut draw: ResMut<CoveredPreviewDraw>,
    preparation: Option<Res<RenderPreparation>>,
    cache: Res<PipelineCache>,
) {
    // The menu covers the preview while it awaits the render acknowledgement.
    // Keep the view prepared for pipeline specialization, but skip drawing it
    // until the first frame that can render the whole scene under that cover.
    let skip = !cfg!(target_os = "windows")
        && preparation.is_some_and(|prep| prep.preview && prep.pending.result.get().is_none())
        && cache.waiting_pipelines().next().is_some();
    if skip {
        draw.skipped_frames += 1;
    } else if draw.skip_scene {
        debug!(
            skipped_frames = draw.skipped_frames,
            "Resume covered preview scene drawing"
        );
    }
    draw.skip_scene = skip;
}

fn draw_preview_scene(draw: Option<Res<CoveredPreviewDraw>>) -> bool {
    draw.is_none_or(|draw| !draw.skip_scene)
}

type PreviewCameras<'w, 's> =
    Query<'w, 's, (&'static Camera, Option<&'static RenderLayers>), With<super::RaceCamera>>;

fn extract_preparation(
    mut commands: Commands,
    pending: Extract<Option<Res<PendingPresentation>>>,
    preview: Extract<Option<Res<PreviewGraphics>>>,
    grounds: Extract<Query<(&Visibility, Option<&PreviewGround>)>>,
    cameras: Extract<PreviewCameras>,
    previous: Option<Res<RenderPreparation>>,
    cache: Option<Res<PipelineCache>>,
) {
    let preview = preview.as_ref().filter(|preview| {
        grounds
            .get(preview.1)
            .is_ok_and(|(visibility, _)| *visibility != Visibility::Hidden)
            && cameras.iter().any(|(camera, layers)| {
                camera.is_active && layers.is_none_or(|layers| *layers != RenderLayers::none())
            })
    });
    let is_preview = pending.is_none();
    match pending
        .as_deref()
        .or_else(|| preview.map(|preview| &preview.0))
    {
        Some(pending)
            if previous
                .as_ref()
                .is_none_or(|previous| !Arc::ptr_eq(&previous.pending.result, &pending.result)) =>
        {
            commands.insert_resource(RenderPreparation {
                pending: pending.clone(),
                first_pipeline: cache.as_ref().map_or(0, |cache| cache.pipelines().count()),
                preview: is_preview,
                preview_ground: preview.and_then(|preview| {
                    grounds
                        .get(preview.1)
                        .ok()
                        .and_then(|(_, ground)| ground.map(|ground| ground.field))
                }),
            });
        }
        None if previous.is_some() => commands.remove_resource::<RenderPreparation>(),
        _ => {}
    }
}

fn finish_preparation(
    cache: Res<PipelineCache>,
    preparation: Res<RenderPreparation>,
    views: Query<(&ExtractedView, &ViewTarget)>,
    transparent: Res<ViewSortedRenderPhases<Transparent3d>>,
    covered_draw: Option<Res<CoveredPreviewDraw>>,
    mut commands: Commands,
) {
    if preparation.pending.result.get().is_some() {
        return;
    }
    let waiting = cache.waiting_pipelines().count();
    let completed = cache.pipelines().count().saturating_sub(waiting);
    if preparation
        .pending
        .progress
        .lock()
        .unwrap()
        .observe(completed, waiting, Instant::now())
    {
        debug!(
            waiting,
            completed,
            preview = preparation.preview,
            "Graphics preparation progress"
        );
    }
    if waiting != 0
        || (preparation.preview
            && !views
                .iter()
                .any(|(_, target)| target.out_texture().is_some()))
        || (preparation.preview && covered_draw.as_ref().is_some_and(|draw| draw.skip_scene))
    {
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
        // The 3D view can submit a sky and UI frame before the track is queued.
        if preparation.preview
            && !views.iter().any(|(view, target)| {
                target.needs_present()
                    && transparent
                        .get(&view.retained_view_entity)
                        .is_some_and(|phase| {
                            phase.items.values().any(|item| {
                                Some(item.entity.1.id()) == preparation.preview_ground
                                    && !item.batch_range.is_empty()
                                    && cache.get_render_pipeline(item.pipeline).is_some()
                            })
                        })
            })
        {
            return;
        }
        debug!(
            preview = preparation.preview,
            load_ms = preparation.pending.since.elapsed().as_secs_f64() * 1000.0,
            "graphics ready"
        );
    }
    let _ = preparation.pending.result.set(failure.map_or(Ok(()), Err));
    if preparation.preview && covered_draw.is_some() {
        commands.remove_resource::<CoveredPreviewDraw>();
    }
}

fn start_first_window_blit(
    views: Query<(&ExtractedCamera, Option<&ResolvedCompositingSpace>)>,
    windows: Query<(&MainEntity, &ExtractedWindow)>,
    mut cache: ResMut<PipelineCache>,
    blit: Res<BlitPipeline>,
    mut pipelines: ResMut<SpecializedRenderPipelines<BlitPipeline>>,
) {
    let Ok((camera, space)) = views.single() else {
        return;
    };
    let (Some(NormalizedRenderTarget::Window(target)), CameraOutputMode::Write { blend_state, .. }) =
        (&camera.target, camera.output_mode)
    else {
        return;
    };
    let Some(format) = windows
        .iter()
        .find(|(entity, window)| entity.id() == target.entity() && window.needs_initial_present)
        .and_then(|(_, window)| window.swap_chain_texture_view_format)
    else {
        return;
    };

    // Bevy waits synchronously for this pipeline just before the first draw.
    // Start the same specialization now so compilation can overlap view setup.
    pipelines.specialize(
        &cache,
        &blit,
        BlitPipelineKey {
            target_format: format,
            blend_state,
            samples: 1,
            source_space: ResolvedCompositingSpace::space(space),
        },
    );
    cache.process_queue();
}

#[derive(Component)]
pub(crate) struct StartupOverlay;
#[derive(Component)]
struct Status;

pub(super) fn install(app: &mut App) {
    glyphs::install(app);
    warmup::install(app);
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render
            .init_resource::<CoveredPreviewDraw>()
            .add_systems(ExtractSchedule, extract_preparation)
            .add_systems(
                RenderGraph,
                choose_covered_preview_draw
                    .in_set(RenderGraphSystems::Begin)
                    .run_if(resource_exists::<CoveredPreviewDraw>),
            )
            .configure_sets(
                Core3d,
                (
                    Core3dSystems::Prepass.run_if(draw_preview_scene),
                    Core3dSystems::MainPass.run_if(draw_preview_scene),
                    Core3dSystems::PostProcess.run_if(draw_preview_scene),
                ),
            )
            .add_systems(
                Render,
                finish_preparation
                    .after(RenderSystems::Render)
                    .run_if(resource_exists::<RenderPreparation>),
            );
        // Bevy compiles pipelines synchronously on macOS and WebAssembly.
        if cfg!(not(any(target_os = "macos", target_arch = "wasm32"))) {
            render.add_systems(
                Render,
                start_first_window_blit
                    .in_set(RenderSystems::PrepareViews)
                    .after(prepare_windows)
                    .before(prepare_view_targets)
                    .run_if(|windows: Query<&ExtractedWindow>| {
                        windows.iter().any(|window| window.needs_initial_present)
                    }),
            );
        }
        app.insert_resource(WaitForRenderer)
            .insert_resource(WaitForPreviewRenderer);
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
            crate::menu::theme::panel(Color::srgb(0.01, 0.015, 0.025)),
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
                    crate::menu::theme::text(Color::WHITE),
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
                            border: UiRect::all(px(1)),
                            ..default()
                        },
                        BorderColor::all(Color::srgb(0.45, 0.48, 0.52)),
                        crate::menu::theme::panel(Color::srgb(0.13, 0.17, 0.23)),
                    ))
                    .with_child((
                        Text::new("Back to menu"),
                        crate::menu::theme::text(Color::WHITE),
                    ))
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
        RacePhase::Loading => presentation.as_ref().map_or_else(
            || "Loading track and cars...".into(),
            |pending| pending.loading_text("Preparing race graphics..."),
        ),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loading_hint_tracks_new_work_and_clears_when_ready() {
        let pending = PendingPresentation::default();
        let label = || pending.loading_text("Loading...");
        assert_eq!(label(), "Loading...");
        pending
            .progress
            .lock()
            .unwrap()
            .observe(2, 4, Instant::now());
        assert_eq!(label(), "Preparing graphics... 4 pending");
        pending
            .progress
            .lock()
            .unwrap()
            .observe(2, 6, Instant::now());
        assert_eq!(label(), "Preparing graphics... 6 pending");
        pending.complete_for_test(Ok(()));
        assert_eq!(label(), "Loading...");
    }

    #[test]
    fn slow_shader_compilation_only_times_out_when_progress_stops() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut progress = PipelineProgress::default();
        // Hidden previews wait for the renderer. Race loading already has a deadline.
        assert!(!progress.stalled(None, at(30)));
        assert!(progress.stalled(Some(start), at(30)));
        assert!(progress.observe(0, 2, at(0)));
        assert!(progress.observe(1, 1, at(25)));
        assert!(!progress.observe(1, 3, at(36)));
        assert!(!progress.observe(0, 3, at(45)));
        assert!(!progress.stalled(None, at(54)));
        assert!(progress.stalled(None, at(55)));
        assert!(progress.stalled(Some(start), at(55)));
    }
}
