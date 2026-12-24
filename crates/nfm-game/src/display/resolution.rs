//! Integer scaling affects the scene only. Keep the window, UI and camera
//! projection in their original coordinate systems, including on high-density screens.
use crate::{
    menu::settings::{Panel, Values},
    presentation::RaceCamera,
};
use bevy::{
    camera::CameraOutputMode,
    core_pipeline::{Core3d, Core3dSystems, upscaling::upscaling},
    ecs::schedule::ScheduleCleanupPolicy,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        camera::ExtractedCamera,
        extract_component::{ExtractComponent, ExtractComponentPlugin},
        render_phase::ViewSortedRenderPhases,
        render_resource::RenderPassDescriptor,
        renderer::{RenderContext, ViewQuery},
        view::{ExtractedView, ViewTarget},
    },
    ui_render::{TransparentUi, UiCameraView, ui_pass},
};

pub(crate) fn scene_size(output: UVec2, divisor: u32) -> UVec2 {
    if supported(output, divisor) {
        output / divisor
    } else {
        output
    }
}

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
    let scaled = scene_size(size, divisor);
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

/// Present only on reduced render views. The main-world camera and extracted
/// UI view keep the full physical size for projection, input and text layout.
#[derive(Component)]
pub(crate) struct ScaledOutput(pub UVec2);

fn install_renderer(app: &mut App) {
    app.add_plugins(ExtractComponentPlugin::<SceneScale>::default());
    let render = app.sub_app_mut(RenderApp);
    render.add_systems(
        Render,
        (
            size_scene
                .after(RenderSystems::ExtractCommands)
                .before(RenderSystems::CreateViews),
            match_ui_format
                .after(RenderSystems::PrepareViews)
                .before(RenderSystems::Queue),
        ),
    );
    // Bevy normally blends UI into the scene before its final nearest blit.
    // Scaled views instead blend directly into the native output afterwards.
    render
        .world_mut()
        .schedule_scope(Core3d, |world, schedule| {
            let removed = schedule
                .remove_systems_in_set(ui_pass, world, ScheduleCleanupPolicy::RemoveSystemsOnly)
                .expect("Bevy 3D UI pass");
            assert_eq!(removed, 1);
            schedule.add_systems((
                ui_pass
                    .run_if(native)
                    .after(Core3dSystems::PostProcess)
                    .before(upscaling),
                draw_native_ui.after(upscaling),
            ));
        });
}

fn native(view: ViewQuery<Has<ScaledOutput>>) -> bool {
    !view.into_inner()
}

// Extraction supplies fresh native dimensions each frame. Change them before
// allocation so color, depth, MSAA, viewport uniforms and tonemapping agree.
fn size_scene(
    mut commands: Commands,
    mut views: Query<(
        Entity,
        &SceneScale,
        &mut ExtractedCamera,
        &mut ExtractedView,
        Option<&ScaledOutput>,
    )>,
) {
    for (entity, scale, mut camera, mut view, previous) in &mut views {
        if camera.viewport.is_none()
            && let Some(output) = camera.physical_target_size
            && let size = scene_size(output, scale.0)
            && size != output
        {
            camera.physical_target_size = Some(size);
            camera.physical_viewport_size = Some(size);
            view.viewport.z = size.x;
            view.viewport.w = size.y;
            if previous.is_none_or(|current| current.0 != output) {
                commands.entity(entity).insert(ScaledOutput(output));
            }
        } else if previous.is_some() {
            commands.entity(entity).remove::<ScaledOutput>();
        }
    }
}

fn match_ui_format(
    cameras: Query<(&UiCameraView, &ViewTarget), With<ScaledOutput>>,
    mut views: Query<&mut ExtractedView>,
) {
    for (ui, target) in &cameras {
        if let Some(format) = target.out_texture_view_format()
            && let Ok(mut view) = views.get_mut(ui.0)
        {
            view.target_format = format;
        }
    }
}

fn draw_native_ui(
    world: &World,
    view: ViewQuery<(&ViewTarget, &ExtractedCamera, &UiCameraView), With<ScaledOutput>>,
    views: Query<&ExtractedView>,
    phases: Res<ViewSortedRenderPhases<TransparentUi>>,
    mut ctx: RenderContext,
) {
    let (target, camera, ui) = view.into_inner();
    if matches!(camera.output_mode, CameraOutputMode::Skip) {
        return;
    }
    let Ok(view) = views.get(ui.0) else { return };
    let Some(phase) = phases.get(&view.retained_view_entity) else {
        return;
    };
    if phase.items.is_empty() {
        return;
    }
    let Some(attachment) = target.out_texture_color_attachment(None) else {
        return;
    };
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("native UI over scaled scene"),
        color_attachments: &[Some(attachment)],
        ..default()
    });
    if let Err(error) = phase.render(&mut pass, world, ui.0) {
        error!(?error, "Native UI draw failed");
    }
}

/// Inspect the actual attachments, since an undersized viewport in native
/// textures can produce exactly the same screenshot.
#[cfg(test)]
pub(crate) fn check_attachments(app: &mut App) {
    use bevy::render::view::ViewDepthStencilTexture;
    app.sub_app_mut(RenderApp).add_systems(
        Core3d,
        (|view: ViewQuery<(
            &SceneScale,
            &ViewTarget,
            &ViewDepthStencilTexture,
            &UiCameraView,
            &Msaa,
        )>,
          ui: Query<&ExtractedView>| {
            let (scale, target, depth, ui_camera, samples) = view.into_inner();
            let viewport = ui.get(ui_camera.0).unwrap().viewport;
            let output = UVec2::new(viewport.z, viewport.w);
            let expected = scene_size(output, scale.0);
            assert_eq!(
                target.sampled_main_texture().is_some(),
                *samples != Msaa::Off
            );
            for texture in [
                Some(target.main_texture()),
                Some(target.main_texture_other()),
                target.sampled_main_texture(),
                Some(depth.texture()),
            ]
            .into_iter()
            .flatten()
            {
                assert_eq!(UVec2::new(texture.width(), texture.height()), expected);
            }
        })
        .before(Core3dSystems::MainPass),
    );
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
