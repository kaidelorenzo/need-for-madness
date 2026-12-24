//! Integer scaling affects the scene only. Keep the window, UI and camera
//! projection in their original coordinate systems, including on high-density screens.
use crate::{
    menu::settings::{Panel, Values},
    presentation::RaceCamera,
};
use bevy::{
    camera::MainPassResolutionOverride,
    core_pipeline::{
        Core3d, Core3dSystems,
        blit::{BlitPipeline, BlitPipelineKey},
    },
    prelude::*,
    render::{
        GpuResourceAppExt, Render, RenderApp, RenderSystems,
        camera::ExtractedCamera,
        extract_component::{ExtractComponent, ExtractComponentPlugin},
        render_resource::{
            CachedRenderPipelineId, LoadOp, Operations, PipelineCache, RenderPassColorAttachment,
            RenderPassDescriptor, SpecializedRenderPipeline, StoreOp, TextureFormat,
        },
        renderer::{RenderContext, ViewQuery},
        view::ViewTarget,
    },
};

fn supported(size: UVec2, divisor: u32) -> bool {
    divisor == 1
        || ((2..=4).contains(&divisor)
            && size.min_element() > 0
            && size.x.is_multiple_of(divisor)
            && size.y.is_multiple_of(divisor))
}

pub(crate) fn cycle(size: UVec2, current: u32, forward: bool) -> u32 {
    let start = if supported(size, current) { current } else { 1 };
    (1..=4)
        .map(|step| (start - 1 + step * if forward { 1 } else { 3 }) % 4 + 1)
        .find(|&d| supported(size, d))
        .unwrap_or(1)
}

pub(crate) fn label(size: UVec2, divisor: u32) -> String {
    let scale = if !supported(size, divisor) || divisor == 1 {
        "Native".to_owned()
    } else {
        format!("1/{divisor}")
    };
    if size.min_element() == 0 {
        return format!("Resolution: {scale}");
    }
    let scaled = if supported(size, divisor) {
        size / divisor
    } else {
        size
    };
    format!("Resolution: {scale} ({}×{})", scaled.x, scaled.y)
}

#[derive(Component, Clone, Copy, ExtractComponent)]
#[extract_app(RenderApp)]
struct SceneScale(u32);

pub(crate) fn install(app: &mut App) {
    if app.get_sub_app(RenderApp).is_none() {
        return;
    }
    app.add_systems(PostUpdate, apply);
    install_renderer(app);
}

fn apply(
    mut commands: Commands,
    panel: Res<Panel>,
    values: Res<Values>,
    cameras: Query<(Entity, Option<&SceneScale>), With<RaceCamera>>,
) {
    if panel.open && !panel.closing {
        return;
    }
    for (entity, old) in &cameras {
        let divisor = values.display.render_divisor;
        if old.is_none_or(|scale| scale.0 != divisor) {
            commands.entity(entity).insert(SceneScale(divisor));
        }
    }
}

#[derive(Resource)]
struct ScaleShader(Handle<Shader>);
#[derive(Resource, Default)]
struct Pipelines(std::collections::HashMap<(TextureFormat, u32), CachedRenderPipelineId>);
#[derive(Component)]
struct Expand(CachedRenderPipelineId);

fn install_renderer(app: &mut App) {
    let shader = app
        .world_mut()
        .resource_mut::<Assets<Shader>>()
        .add(Shader::from_wgsl(
            include_str!("resolution.wgsl"),
            "resolution.wgsl",
        ));
    app.add_plugins(ExtractComponentPlugin::<SceneScale>::default());
    app.sub_app_mut(RenderApp)
        .insert_resource(ScaleShader(shader))
        .init_gpu_resource::<Pipelines>()
        .add_systems(Render, prepare.in_set(RenderSystems::Queue))
        .add_systems(Core3d, expand.in_set(Core3dSystems::EarlyPostProcess));
}

// Only reduce the viewport when the matching expansion pipeline is ready.
// Recheck the extracted physical size every frame, including monitor changes.
fn prepare(
    mut commands: Commands,
    views: Query<(
        Entity,
        &SceneScale,
        &ExtractedCamera,
        &ViewTarget,
        Has<Expand>,
    )>,
    shader: Res<ScaleShader>,
    blit: Res<BlitPipeline>,
    cache: Res<PipelineCache>,
    mut pipelines: ResMut<Pipelines>,
) {
    for (entity, scale, camera, target, active) in &views {
        let divisor = scale.0;
        if divisor > 1
            && camera.viewport.is_none()
            && let Some(size) = camera.physical_target_size
            && supported(size, divisor)
        {
            let format = target.main_texture_format();
            let id = *pipelines.0.entry((format, divisor)).or_insert_with(|| {
                let mut desc = blit.specialize(BlitPipelineKey {
                    target_format: format,
                    blend_state: None,
                    samples: 1,
                    source_space: None,
                });
                desc.label = Some("integer scene expansion".into());
                let fragment = desc
                    .fragment
                    .as_mut()
                    .expect("Bevy blit has a fragment shader");
                fragment.shader = shader.0.clone();
                fragment.entry_point = Some(format!("expand_{divisor}").into());
                cache.queue_render_pipeline(desc)
            });
            if cache.get_render_pipeline(id).is_some() {
                commands
                    .entity(entity)
                    .insert((MainPassResolutionOverride(size / divisor), Expand(id)));
                continue;
            }
        }
        if active {
            commands
                .entity(entity)
                .remove::<(MainPassResolutionOverride, Expand)>();
        }
    }
}

fn expand(
    view: ViewQuery<(&ViewTarget, Option<&Expand>)>,
    cache: Res<PipelineCache>,
    blit: Res<BlitPipeline>,
    mut ctx: RenderContext,
) {
    let (target, Some(expand)) = view.into_inner() else {
        return;
    };
    let Some(pipeline) = cache.get_render_pipeline(expand.0) else {
        return;
    };
    let write = target.post_process_write();
    let group = blit.create_bind_group(ctx.render_device(), write.source, &cache);
    let mut pass = ctx
        .command_encoder()
        .begin_render_pass(&RenderPassDescriptor {
            label: Some("integer scene expansion"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: write.destination,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(LinearRgba::BLACK.into()),
                    store: StoreOp::Store,
                },
            })],
            ..default()
        });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &group, &[]);
    pass.draw(0..3, 0..1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_integer_sizes_are_selectable_in_either_direction() {
        for (size, choices) in [
            (UVec2::new(3840, 2160), &[1, 2, 3, 4][..]),
            (UVec2::new(2560, 1440), &[1, 2, 4][..]),
            (UVec2::new(1366, 768), &[1, 2][..]),
            (UVec2::new(1920, 1079), &[1][..]),
            (UVec2::new(0, 0), &[1][..]),
        ] {
            for (i, &current) in choices.iter().enumerate() {
                let next = choices[(i + 1) % choices.len()];
                assert_eq!(cycle(size, current, true), next);
                assert_eq!(cycle(size, next, false), current);
            }
        }
    }
}
