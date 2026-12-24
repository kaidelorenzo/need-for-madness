//! Draws the graphics settings indicator straight to the window while targets allocate.
use super::{Targets, Transition, cover};
use bevy::{
    ecs::schedule::ScheduleCleanupPolicy,
    pbr::prepare_lights,
    prelude::*,
    render::{
        GpuResourceAppExt, Render, RenderApp, RenderSystems,
        camera::{ExtractedCamera, sort_cameras},
        render_asset::RenderAssetBytesPerFrameLimiter,
        render_resource::{
            CachedRenderPipelineId, ColorTargetState, ColorWrites, CommandEncoderDescriptor,
            FragmentState, LoadOp, Operations, PipelineCache, RenderPassColorAttachment,
            RenderPassDescriptor, RenderPipelineDescriptor, StoreOp, TextureFormat, VertexState,
        },
        renderer::{RenderDevice, RenderQueue},
        view::window::{ExtractedWindow, prepare_windows},
    },
    shader::Shader,
};
use std::time::Instant;

#[derive(Resource)]
struct SpinnerShader(Handle<Shader>);

#[derive(Resource)]
pub(super) struct Spinner {
    pipeline: Option<(TextureFormat, CachedRenderPipelineId)>,
    pub(super) active: bool,
    clock: Instant,
}

impl Default for Spinner {
    fn default() -> Self {
        Self {
            pipeline: None,
            active: false,
            clock: Instant::now(),
        }
    }
}

pub(super) fn install(app: &mut App) {
    let shader = app
        .world_mut()
        .resource_mut::<Assets<Shader>>()
        .add(Shader::from_wgsl(
            include_str!("spinner.wgsl"),
            "hdr_spinner.wgsl",
        ));
    let render = app.sub_app_mut(RenderApp);
    // Preserve Bevy's light preparation order and skip its staging work while
    // the spinner draws directly to the window.
    render
        .world_mut()
        .schedule_scope(Render, |world, schedule| {
            let removed = schedule
                .remove_systems_in_set(
                    prepare_lights,
                    world,
                    ScheduleCleanupPolicy::RemoveSystemsOnly,
                )
                .expect("Bevy PBR light preparation");
            assert_eq!(removed, 1);
            schedule.add_systems(
                prepare_lights
                    .in_set(RenderSystems::CreateViews)
                    .after(sort_cameras)
                    .run_if(scene_frame),
            );
        });
    render
        .insert_resource(SpinnerShader(shader))
        .init_gpu_resource::<Spinner>()
        // Asset ingestion and cleanup must still consume this frame's extraction.
        // The direct cover only replaces view preparation, phase construction and drawing.
        .configure_sets(
            Render,
            (
                RenderSystems::PrepareViews,
                RenderSystems::Queue,
                RenderSystems::PhaseSort,
                RenderSystems::Prepare,
                RenderSystems::Render,
            )
                .run_if(scene_frame),
        )
        .add_systems(
            Render,
            (
                select
                    .after(RenderSystems::ExtractCommands)
                    .before(RenderSystems::PrepareAssets)
                    .before(RenderSystems::CreateViews),
                queue_pipeline
                    .after(prepare_windows)
                    .in_set(RenderSystems::PrepareViews),
                // Use the regular surface acquisition system exactly once per frame.
                (acquire_window, draw)
                    .chain()
                    .run_if(|spinner: Res<Spinner>| spinner.active)
                    .after(RenderSystems::Render)
                    .before(RenderSystems::Cleanup)
                    .before(super::progress),
            ),
        );
}

fn scene_frame(spinner: Res<Spinner>) -> bool {
    !spinner.active
}

fn select(
    transition: Option<Res<Transition>>,
    targets: Res<Targets>,
    cache: Res<PipelineCache>,
    windows: Query<&ExtractedWindow>,
    cameras: Query<&ExtractedCamera>,
    mut spinner: ResMut<Spinner>,
    mut budget: ResMut<RenderAssetBytesPerFrameLimiter>,
) {
    spinner.active = targets.task.is_some()
        && transition.is_some_and(|transition| {
            transition.request.as_ref().is_some_and(|request| {
                windows.single().is_ok_and(|window| {
                    !window.needs_initial_present
                        && !window.size_changed
                        && !window.present_mode_changed
                        && request.output_size
                            == UVec2::new(window.physical_width, window.physical_height)
                        && spinner.pipeline.is_some_and(|(format, pipeline)| {
                            window.swap_chain_texture_view_format == Some(format)
                                && cache.get_render_pipeline(pipeline).is_some()
                        })
                })
            })
        })
        && cameras.iter().any(|camera| camera.order == cover::ORDER);
    // Hold sized asset uploads while the worker allocates render targets.
    // Normal uploads resume on the next scene frame. Bevy continues
    // processing asset removals during the cover.
    if spinner.active {
        budget.max_bytes = Some(0);
    }
}

fn queue_pipeline(
    windows: Query<&ExtractedWindow>,
    shader: Res<SpinnerShader>,
    cache: Res<PipelineCache>,
    mut spinner: ResMut<Spinner>,
) {
    let Some(format) = windows
        .single()
        .ok()
        .filter(|window| !window.needs_initial_present)
        .and_then(|window| window.swap_chain_texture_view_format)
    else {
        return;
    };
    if spinner.pipeline.is_some_and(|(cached, _)| cached == format) {
        return;
    }
    let pipeline = cache.queue_render_pipeline(RenderPipelineDescriptor {
        label: Some("HDR loading spinner".into()),
        vertex: VertexState {
            shader: shader.0.clone(),
            entry_point: Some("spinner_vertex".into()),
            ..default()
        },
        fragment: Some(FragmentState {
            shader: shader.0.clone(),
            entry_point: Some("spinner_fragment".into()),
            targets: vec![Some(ColorTargetState {
                format,
                blend: None,
                write_mask: ColorWrites::ALL,
            })],
            ..default()
        }),
        ..default()
    });
    spinner.pipeline = Some((format, pipeline));
}

fn acquire_window(world: &mut World) {
    world
        .run_system_cached(prepare_windows)
        .expect("Bevy surface acquisition");
}

#[expect(
    clippy::cast_precision_loss,
    reason = "GPU texture dimensions are exactly representable as f32"
)]
fn draw(
    mut windows: Query<&mut ExtractedWindow>,
    spinner: Res<Spinner>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let Ok(mut window) = windows.single_mut() else {
        return;
    };
    let Some((format, pipeline)) = spinner.pipeline else {
        return;
    };
    let (Some(view), Some(pipeline)) = (
        window.swap_chain_texture_view.as_ref(),
        cache.get_render_pipeline(pipeline),
    ) else {
        return;
    };
    if window.swap_chain_texture_view_format != Some(format) {
        return;
    }

    let width = window.physical_width as f32;
    let height = window.physical_height as f32;
    let side = width.min(height).min(512.0);
    // Pass the animation phase as the instance index so there is no per-frame upload.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "at most 119 phases in one second"
    )]
    let phase = (u64::from(spinner.clock.elapsed().subsec_nanos()) * 120 / 1_000_000_000) as u32;
    let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("HDR loading spinner"),
    });
    {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("HDR loading spinner"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(LinearRgba::BLACK.into()),
                    store: StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_viewport(
            (width - side) * 0.5,
            (height - side) * 0.5,
            side,
            side,
            0.0,
            1.0,
        );
        pass.set_pipeline(pipeline);
        pass.draw(0..3, phase..phase + 1);
    }
    queue.submit([encoder.finish()]);
    window.present(&queue);
}
