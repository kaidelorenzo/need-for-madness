//! Ground, non-solid relief, then solids inside the existing main opaque pass.
//! Reuses Bevy's prepared material commands/batches and attachments. The retained
//! queues are restored after transparency so Bevy's cached queueing remains valid.
use super::StageOrder;
use bevy::render::sync_world::{MainEntity, MainEntityHashMap};
use bevy::{
    camera::{MainPassResolutionOverride, Viewport},
    core_pipeline::{Core3d, Core3dSystems},
    core_pipeline::{
        core_3d::{
            AlphaMask3d, Opaque3d, Transparent3d, main_opaque_pass_3d, main_transparent_pass_3d,
        },
        skybox::{SkyboxBindGroup, SkyboxPipelineId},
    },
    ecs::schedule::ScheduleCleanupPolicy,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        camera::ExtractedCamera,
        diagnostic::RecordDiagnostics,
        render_phase::{SortedRenderPhase, ViewBinnedRenderPhases, ViewSortedRenderPhases},
        render_resource::{PipelineCache, RenderPassDescriptor, StoreOp},
        renderer::{RenderContext, ViewQuery},
        view::{
            ExtractedView, RetainedViewEntity, ViewDepthStencilTexture, ViewTarget,
            ViewUniformOffset,
        },
    },
};
use std::collections::HashMap;

#[derive(Default)]
struct Parts {
    ground: SortedRenderPhase<Transparent3d>,
    relief: SortedRenderPhase<Transparent3d>,
}
#[derive(Resource, Default)]
struct GroundPhases(HashMap<RetainedViewEntity, Parts>);

pub(super) struct Plugin;
impl bevy::prelude::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render
                .init_resource::<GroundPhases>()
                .add_systems(Render, cleanup.in_set(RenderSystems::Cleanup));
        }
    }
    fn finish(&self, app: &mut App) {
        let Some(render) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render
            .world_mut()
            .schedule_scope(Core3d, |world, schedule| {
                schedule
                    .remove_systems_in_set(
                        main_opaque_pass_3d,
                        world,
                        ScheduleCleanupPolicy::RemoveSystemsOnly,
                    )
                    .expect("the pinned Bevy opaque pass exists");
                schedule.add_systems(
                    (partition, opaque)
                        .chain()
                        .before(main_transparent_pass_3d)
                        .in_set(Core3dSystems::MainPass),
                );
                schedule.add_systems(
                    restore
                        .after(main_transparent_pass_3d)
                        .in_set(Core3dSystems::MainPass),
                );
            });
    }
}
fn partition(
    view: ViewQuery<&ExtractedView>,
    tags: Query<(&MainEntity, &StageOrder)>,
    mut categories: Local<MainEntityHashMap<StageOrder>>,
    mut transparent: ResMut<ViewSortedRenderPhases<Transparent3d>>,
    mut ground: ResMut<GroundPhases>,
) {
    let id = view.into_inner().retained_view_entity;
    let Some(phase) = transparent.get_mut(&id) else {
        return;
    };
    // Prepared mesh items deliberately have Entity::PLACEHOLDER as their
    // render entity in Bevy 0.20. Route using their real main-world identity.
    categories.clear();
    categories.extend(tags.iter().map(|(entity, kind)| (*entity, *kind)));
    let parts = ground.0.entry(id).or_default();
    debug_assert!(
        parts.ground.items.is_empty() && parts.relief.items.is_empty(),
        "previous frame restored its retained items"
    );
    // Each category has distinct material/pipeline keys. Whole batches stay
    // together, preserving their instance ranges after this stable partition.
    for (_, item) in phase
        .items
        .extract_if(.., |_, item| categories.contains_key(&item.entity.1))
    {
        match categories.get(&item.entity.1).expect("selected by marker") {
            StageOrder::Ground => parts.ground.add_retained(item),
            StageOrder::Relief => parts.relief.add_retained(item),
        }
    }
}
fn cleanup(
    mut ground: ResMut<GroundPhases>,
    transparent: Res<ViewSortedRenderPhases<Transparent3d>>,
) {
    ground.0.retain(|view, _| transparent.contains_key(view));
}

fn restore(
    view: ViewQuery<&ExtractedView>,
    mut transparent: ResMut<ViewSortedRenderPhases<Transparent3d>>,
    mut ground: ResMut<GroundPhases>,
) {
    let id = view.into_inner().retained_view_entity;
    let (Some(phase), Some(parts)) = (transparent.get_mut(&id), ground.0.get_mut(&id)) else {
        return;
    };
    for (_, item) in parts
        .ground
        .items
        .drain(..)
        .chain(parts.relief.items.drain(..))
    {
        phase.add_retained(item);
    }
}

// Based on Bevy 0.20's main_opaque_pass_3d (MIT/Apache-2.0). Keeping one render
// pass avoids another MSAA color/depth attachment store/load at native resolution.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn opaque(
    world: &World,
    view: ViewQuery<(
        &ExtractedCamera,
        &ExtractedView,
        &ViewTarget,
        &ViewDepthStencilTexture,
        Option<&SkyboxPipelineId>,
        Option<&SkyboxBindGroup>,
        &ViewUniformOffset,
        Option<&MainPassResolutionOverride>,
    )>,
    opaque: Res<ViewBinnedRenderPhases<Opaque3d>>,
    masked: Res<ViewBinnedRenderPhases<AlphaMask3d>>,
    ground: Res<GroundPhases>,
    pipelines: Res<PipelineCache>,
    mut ctx: RenderContext,
) {
    let entity = view.entity();
    let (camera, view, target, depth, skybox, skybox_group, offset, resolution) = view.into_inner();
    let (Some(opaque), Some(masked)) = (
        opaque.get(&view.retained_view_entity),
        masked.get(&view.retained_view_entity),
    ) else {
        return;
    };
    let diagnostics = ctx.diagnostic_recorder();
    let color = [Some(target.get_color_attachment())];
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("main_opaque_pass_3d"),
        color_attachments: &color,
        depth_stencil_attachment: Some(depth.get_attachment(StoreOp::Store)),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    let diagnostics = diagnostics.as_deref();
    let span = diagnostics.pass_span(&mut pass, "main_opaque_pass_3d");
    if let Some(viewport) =
        Viewport::from_viewport_and_override(camera.viewport.as_ref(), resolution)
    {
        pass.set_camera_viewport(&viewport);
    }
    // Background must precede relief too: a skybox normally draws last because
    // opaque surfaces write depth, while this non-solid artwork intentionally does not.
    if let (Some(skybox), Some(SkyboxBindGroup(group))) = (skybox, skybox_group)
        && let Some(pipeline) = pipelines.get_render_pipeline(skybox.0)
    {
        pass.set_render_pipeline(pipeline);
        pass.set_bind_group(0, &group.0, &[offset.offset, group.1]);
        pass.draw(0..3, 0..1);
    }
    if let Some(parts) = ground.0.get(&view.retained_view_entity) {
        if let Err(error) = parts.ground.render(&mut pass, world, entity) {
            error!(?error, "ground draw failed");
        }
        if let Err(error) = parts.relief.render(&mut pass, world, entity) {
            error!(?error, "relief draw failed");
        }
    }
    if let Err(error) = opaque.render(&mut pass, world, entity) {
        error!(?error, "opaque draw failed");
    }
    if let Err(error) = masked.render(&mut pass, world, entity) {
        error!(?error, "masked draw failed");
    }
    span.end(&mut pass);
}
