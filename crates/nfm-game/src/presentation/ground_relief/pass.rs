//! Draw ground, non-solid relief, and solids using Bevy's prepared phases.
//! Multisampled views can also draw transparency before the color resolve.
//! Restore the retained queues after drawing so Bevy's cached queueing stays valid.
use super::StageOrder;
use bevy::render::sync_world::{MainEntity, MainEntityHashMap};
use bevy::{
    camera::{MainPassResolutionOverride, Viewport},
    core_pipeline::{Core3d, Core3dSystems},
    core_pipeline::{
        core_3d::{
            AlphaMask3d, Opaque3d, Transparent3d, main_opaque_pass_3d, main_transparent_pass_3d,
        },
        oit::OrderIndependentTransparencySettings,
        skybox::{SkyboxBindGroup, SkyboxPipelineId},
    },
    ecs::schedule::ScheduleCleanupPolicy,
    pbr::{ExtractedAtmosphere, Transmissive3d},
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
    ground_ranges: [usize; 2],
}
#[derive(Resource, Default)]
struct GroundPhases(HashMap<RetainedViewEntity, Parts>);

pub(super) struct Plugin;
impl bevy::prelude::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render
                .init_resource::<GroundPhases>()
                .add_systems(
                    Render,
                    front_to_back_ground
                        .after(RenderSystems::PhaseSort)
                        .before(RenderSystems::PrepareResourcesBatchPhases),
                )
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
                schedule
                    .remove_systems_in_set(
                        main_transparent_pass_3d,
                        world,
                        ScheduleCleanupPolicy::RemoveSystemsOnly,
                    )
                    .expect("the pinned Bevy transparent pass exists");
                schedule.add_systems(
                    (
                        (partition, draw_main_pass)
                            .chain()
                            .before(main_opaque_pass_3d)
                            .before(main_transparent_pass_3d),
                        main_transparent_pass_3d.run_if(needs_separate_transparency),
                        restore.after(main_transparent_pass_3d),
                    )
                        .in_set(Core3dSystems::MainPass),
                );
            });
    }
}

/// These materials borrow the transparent queue only for routing; their
/// specialized pipelines disable blending and write depth. Draw the visually
/// upper layers first so depth testing rejects the covered ground fragments.
fn front_to_back_ground(
    tags: Query<(&MainEntity, &StageOrder)>,
    mut categories: Local<MainEntityHashMap<StageOrder>>,
    mut transparent: ResMut<ViewSortedRenderPhases<Transparent3d>>,
) {
    categories.clear();
    categories.extend(tags.iter().map(|(entity, kind)| (*entity, *kind)));
    for phase in transparent.values_mut() {
        let mut ground = phase
            .items
            .extract_if(.., |_, item| {
                matches!(categories.get(&item.entity.1), Some(StageOrder::Ground(_)))
            })
            .collect::<Vec<_>>();
        ground.sort_by_key(|(_, item)| match categories.get(&item.entity.1) {
            Some(StageOrder::Ground(order)) => *order,
            _ => unreachable!("only ground items were extracted"),
        });
        phase.items.extend(ground);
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
    parts.ground_ranges = [0; 2];
    // Each category has distinct material/pipeline keys. Whole batches stay
    // together, preserving their instance ranges after this stable partition.
    for (_, item) in phase
        .items
        .extract_if(.., |_, item| categories.contains_key(&item.entity.1))
    {
        match categories.get(&item.entity.1).expect("selected by marker") {
            StageOrder::Ground(order) => {
                // Road layer offsets are negative, backdrops share layer zero,
                // and the decorative field draws behind them with a positive key.
                parts.ground_ranges[0] += usize::from(*order < 0);
                parts.ground_ranges[1] += usize::from(*order <= 0);
                parts.ground.add_retained(item);
            }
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

fn needs_separate_transparency(
    world: &World,
    view: ViewQuery<(&ExtractedView, &ViewTarget)>,
) -> bool {
    let entity = view.entity();
    let (view, target) = view.into_inner();
    !can_draw_transparency_inline(world, entity, view, target)
}

fn can_draw_transparency_inline(
    world: &World,
    entity: Entity,
    view: &ExtractedView,
    target: &ViewTarget,
) -> bool {
    // Transmission and atmosphere use the opaque result before transparency.
    // Bevy's OIT pass also checks its resolve pipeline before drawing.
    target.sampled_main_texture().is_some()
        && world.get::<ExtractedAtmosphere>(entity).is_none()
        && world
            .get::<OrderIndependentTransparencySettings>(entity)
            .is_none()
        && world
            .get_resource::<ViewSortedRenderPhases<Transmissive3d>>()
            .and_then(|phases| phases.get(&view.retained_view_entity))
            .is_none_or(|phase| phase.items.is_empty())
}

// Based on Bevy 0.20's main_opaque_pass_3d (MIT/Apache-2.0).
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn draw_main_pass(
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
    transparent: Res<ViewSortedRenderPhases<Transparent3d>>,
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
    if let Some(viewport) =
        Viewport::from_viewport_and_override(camera.viewport.as_ref(), resolution)
    {
        pass.set_camera_viewport(&viewport);
    }
    // Background must precede relief too: a skybox normally draws last because
    // opaque surfaces write depth, while this non-solid artwork intentionally does not.
    let skybox_span = diagnostics.pass_span(&mut pass, "nfm_skybox");
    if let (Some(skybox), Some(SkyboxBindGroup(group))) = (skybox, skybox_group)
        && let Some(pipeline) = pipelines.get_render_pipeline(skybox.0)
    {
        pass.set_render_pipeline(pipeline);
        pass.set_bind_group(0, &group.0, &[offset.offset, group.1]);
        pass.draw(0..3, 0..1);
    }
    skybox_span.end(&mut pass);
    if let Some(parts) = ground.0.get(&view.retained_view_entity) {
        if let Some(recorder) = diagnostics {
            let [road, zero] = parts.ground_ranges;
            for (name, range) in [
                ("nfm_road_paint", 0..road),
                ("nfm_ground_layer_zero", road..zero),
                ("nfm_ground_field", zero..parts.ground.items.len()),
            ] {
                if !range.is_empty() {
                    let span = recorder.pass_span(&mut pass, name);
                    if let Err(error) = parts.ground.render_range(&mut pass, world, entity, range) {
                        error!(?error, "ground draw failed");
                    }
                    span.end(&mut pass);
                }
            }
        } else if let Err(error) = parts.ground.render(&mut pass, world, entity) {
            error!(?error, "ground draw failed");
        }
        let relief_span = diagnostics.pass_span(&mut pass, "nfm_relief");
        if let Err(error) = parts.relief.render(&mut pass, world, entity) {
            error!(?error, "relief draw failed");
        }
        relief_span.end(&mut pass);
    }
    let solids_span = diagnostics.pass_span(&mut pass, "nfm_solids");
    if let Err(error) = opaque.render(&mut pass, world, entity) {
        error!(?error, "opaque draw failed");
    }
    solids_span.end(&mut pass);
    let masked_span = diagnostics.pass_span(&mut pass, "nfm_masked");
    if let Err(error) = masked.render(&mut pass, world, entity) {
        error!(?error, "masked draw failed");
    }
    masked_span.end(&mut pass);
    if can_draw_transparency_inline(world, entity, view, target)
        && let Some(phase) = transparent.get(&view.retained_view_entity)
        && !phase.items.is_empty()
    {
        // These draws can use the current MSAA color and depth attachments.
        // Resolve once after blending the final colors for the frame.
        let span = diagnostics.pass_span(&mut pass, "main_transparent_pass_3d");
        if let Err(error) = phase.render(&mut pass, world, entity) {
            error!(?error, "transparent draw failed");
        }
        span.end(&mut pass);
    }
}
