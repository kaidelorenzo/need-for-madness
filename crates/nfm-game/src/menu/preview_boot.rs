//! Submit the first loading panel before publishing the track's render assets.
#![allow(clippy::needless_pass_by_value)]
mod presentation_gate;

use bevy::{
    camera::NormalizedRenderTarget,
    ecs::entity::ContainsEntity,
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderApp, RenderSystems,
        camera::ExtractedCamera,
        render_phase::ViewSortedRenderPhases,
        render_resource::{CachedPipelineState, PipelineCache},
        renderer::render_system,
        sync_world::MainEntity,
        view::{ExtractedView, ExtractedWindow, ViewTarget},
    },
    ui_render::{UiBatch, UiCameraView, render_pass::TransparentUi},
    window::PrimaryWindow,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Default, Resource)]
pub(super) struct FirstMenuFrame(Arc<AtomicBool>);

/// The startup header has a background even before its font atlas is ready.
#[derive(Component)]
pub(super) struct LoadingHeader;

impl FirstMenuFrame {
    pub(super) fn submitted(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    fn mark_submitted(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

#[derive(Resource)]
struct LoadingPanel {
    ack: FirstMenuFrame,
    root: Entity,
    view: Option<Entity>,
}

pub(super) fn install(app: &mut App) {
    // Renderer-free tests and offscreen launches can install the preview as
    // soon as the worker completes.
    let mut windows = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>();
    if windows.iter(app.world()).next().is_none() {
        return;
    }
    if cfg!(target_os = "windows") && app.get_sub_app(RenderApp).is_some() {
        // Publishing the preview must be independent of the loading panel's
        // render target during the initial fullscreen transition.
        app.insert_resource(ClearColor(super::ui::PREVIEW_BACKGROUND));
        return;
    }
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render
            .add_systems(ExtractSchedule, extract_panel)
            .add_systems(
                Render,
                (
                    prepare_panel
                        .after(RenderSystems::Prepare)
                        .before(render_system),
                    confirm_panel.after(render_system),
                )
                    .run_if(resource_exists::<LoadingPanel>),
            );
        app.init_resource::<FirstMenuFrame>()
            .insert_resource(ClearColor(super::ui::PREVIEW_BACKGROUND));
        // The first preview upload can exceed the frame budget even when HDR
        // switching uses the stock path.
        if cfg!(target_os = "linux") {
            presentation_gate::install(app);
        }
    }
}

fn extract_panel(
    mut commands: Commands,
    first: Extract<Res<FirstMenuFrame>>,
    header: Extract<Query<Entity, With<LoadingHeader>>>,
    previous: Option<Res<LoadingPanel>>,
) {
    if first.submitted() {
        if previous.is_some() {
            commands.remove_resource::<LoadingPanel>();
        }
    } else if let Ok(root) = header.single() {
        commands.insert_resource(LoadingPanel {
            ack: first.clone(),
            root,
            view: None,
        });
    }
}

#[cfg(test)]
impl FirstMenuFrame {
    pub(super) fn submit_for_test(&self) {
        self.mark_submitted();
    }
}

fn prepare_panel(
    mut panel: ResMut<LoadingPanel>,
    mut pipelines: ResMut<PipelineCache>,
    windows: Query<(&MainEntity, &ExtractedWindow)>,
    cameras: Query<(Entity, &ExtractedCamera, &UiCameraView, &ViewTarget)>,
    ui_views: Query<&ExtractedView>,
    phases: Res<ViewSortedRenderPhases<TransparentUi>>,
    batches: Query<&UiBatch>,
) {
    for (entity, camera, ui_view, target) in &cameras {
        let Some(NormalizedRenderTarget::Window(window)) = &camera.target else {
            continue;
        };
        let Some((_, window)) = windows
            .iter()
            .find(|(entity, _)| entity.id() == window.entity())
        else {
            continue;
        };
        if target.out_texture().is_none() {
            continue;
        }
        let Ok(ui_view) = ui_views.get(ui_view.0) else {
            continue;
        };
        let Some(phase) = phases.get(&ui_view.retained_view_entity) else {
            continue;
        };
        let Some(index) = phase
            .items
            .values()
            .position(|item| item.entity.1.id() == panel.root)
        else {
            continue;
        };
        // The header may share a draw with the panel background. A queued
        // phase item by itself does not mean its vertices are ready to draw.
        let index = u32::try_from(index).expect("Bevy uses u32 UI item indices");
        let Some(item) = phase.items.values().find(|item| {
            item.batch_range.contains(&index)
                && batches
                    .get(item.entity.0)
                    .is_ok_and(|batch| !batch.range.is_empty())
        }) else {
            continue;
        };
        // The first buffer is allowed to wait for its UI pipeline. Once the
        // window has submitted a frame, let any remaining compile run async.
        if window.needs_initial_present {
            pipelines.block_on_render_pipeline(item.pipeline);
        }
        match pipelines.get_render_pipeline_state(item.pipeline) {
            CachedPipelineState::Ok(_) => panel.view = Some(entity),
            CachedPipelineState::Err(_) => {
                // Render errors are logged by Bevy. Let the regular preview
                // and its error handling continue if the panel cannot draw.
                panel.ack.mark_submitted();
            }
            _ => {}
        }
        return;
    }
}

fn confirm_panel(panel: Res<LoadingPanel>, views: Query<&ViewTarget>) {
    if panel
        .view
        .and_then(|view| views.get(view).ok())
        .is_some_and(ViewTarget::needs_present)
    {
        panel.ack.mark_submitted();
    }
}
