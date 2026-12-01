//! A single-sample UI camera for Settings and graphics changes.
use super::Transition;
use crate::{menu::settings::Panel, presentation::RaceCamera};
use bevy::{
    camera::{CameraOutputMode, ClearColorConfig, visibility::RenderLayers},
    core_pipeline::{
        blit::{BlitPipeline, BlitPipelineKey},
        core_2d::prepare_core_2d_depth_textures,
        schedule::camera_driver,
        upscaling::upscaling,
    },
    ecs::schedule::ScheduleLabel,
    prelude::*,
    render::{
        Render, RenderSystems,
        camera::{CameraRenderGraph, ExtractedCamera, SortedCameras},
        render_resource::{BlendState, PipelineCache, SpecializedRenderPipelines, TextureFormat},
        renderer::RenderGraph,
        view::ExtractedView,
    },
    ui_render::{UiAntiAlias, UiCameraView, UiPipeline, UiPipelineKey, ui_pass},
};

pub(super) const ORDER: isize = 10;

#[derive(Component)]
struct CoverCamera;

#[derive(ScheduleLabel, Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct SettingsUi;

type SceneCamera<'w, 's> = Single<
    'w,
    's,
    (Entity, &'static mut Camera, Has<IsDefaultUiCamera>),
    (With<RaceCamera>, Without<CoverCamera>),
>;

pub(super) fn install(app: &mut App) {
    app.add_systems(Startup, spawn).add_systems(
        PostUpdate,
        route_ui
            .after(super::super::view::apply)
            .before(bevy::camera::CameraUpdateSystems)
            .before(bevy::ui::UiSystems::Prepare),
    );
    configure_render(app);
}

fn configure_render(app: &mut App) {
    app.sub_app_mut(bevy::render::RenderApp)
        .add_systems(
            Render,
            skip_cover_depth
                .in_set(RenderSystems::PrepareResources)
                .before(prepare_core_2d_depth_textures),
        )
        .add_systems(SettingsUi, (ui_pass, upscaling).chain())
        .add_systems(Render, queue_scene_ui.in_set(RenderSystems::Queue))
        .add_systems(RenderGraph, select_draw.before(camera_driver));
}

pub(super) fn warm_pipelines(
    world: &mut World,
    format: TextureFormat,
    output_format: TextureFormat,
    blocking: bool,
) {
    let ui = world.resource_scope(
        |world, mut pipelines: Mut<SpecializedRenderPipelines<UiPipeline>>| {
            pipelines.specialize(
                world.resource::<PipelineCache>(),
                world.resource::<UiPipeline>(),
                UiPipelineKey {
                    target_format: format,
                    anti_alias: true,
                },
            )
        },
    );
    let blit = world.resource_scope(
        |world, mut pipelines: Mut<SpecializedRenderPipelines<BlitPipeline>>| {
            pipelines.specialize(
                world.resource::<PipelineCache>(),
                world.resource::<BlitPipeline>(),
                BlitPipelineKey {
                    target_format: output_format,
                    blend_state: Some(BlendState::REPLACE),
                    samples: 1,
                    source_space: None,
                },
            )
        },
    );
    if blocking {
        let mut pipelines = world.resource_mut::<PipelineCache>();
        pipelines.block_on_render_pipeline(ui);
        pipelines.block_on_render_pipeline(blit);
    }
}

fn skip_cover_depth(
    mut commands: Commands,
    cameras: Query<(Entity, &ExtractedCamera), With<Camera2d>>,
) {
    // UI extraction uses Camera2d in the main world. The cover's render
    // schedule only draws UI and blits it to the output.
    for (entity, camera) in &cameras {
        if camera.schedule == SettingsUi.intern() {
            commands.entity(entity).remove::<Camera2d>();
        }
    }
}

fn spawn(mut commands: Commands) {
    commands.spawn((
        CoverCamera,
        Camera2d,
        CameraRenderGraph::new(SettingsUi),
        Camera {
            is_active: false,
            order: ORDER,
            output_mode: CameraOutputMode::Write {
                blend_state: Some(BlendState::REPLACE),
                clear_color: ClearColorConfig::None,
            },
            ..default()
        },
        Msaa::Off,
        RenderLayers::none(),
    ));
}

fn route_ui(
    panel: Res<Panel>,
    transition: Option<Res<Transition>>,
    mut commands: Commands,
    cover: Single<(Entity, &mut Camera, Has<IsDefaultUiCamera>), With<CoverCamera>>,
    scene: SceneCamera,
) {
    let (cover_entity, mut cover, cover_default) = cover.into_inner();
    let (scene_entity, mut scene, scene_default) = scene.into_inner();
    let cover_active = panel.open || transition.is_some_and(|transition| transition.active());
    if cover.is_active != cover_active {
        cover.is_active = cover_active;
        scene.output_mode = if cover_active {
            CameraOutputMode::Skip
        } else {
            CameraOutputMode::default()
        };
    }
    for (entity, previous, enabled) in [
        (cover_entity, cover_default, cover_active),
        (scene_entity, scene_default, !cover_active),
    ] {
        if previous != enabled {
            if enabled {
                commands.entity(entity).insert(IsDefaultUiCamera);
            } else {
                commands.entity(entity).remove::<IsDefaultUiCamera>();
            }
        }
    }
}

fn queue_scene_ui(
    transition: Option<Res<Transition>>,
    cameras: Query<(&ExtractedCamera, &UiCameraView, Option<&UiAntiAlias>)>,
    views: Query<&ExtractedView>,
    cache: Res<PipelineCache>,
    ui_pipeline: Res<UiPipeline>,
    mut pipelines: ResMut<SpecializedRenderPipelines<UiPipeline>>,
) {
    let Some(request) = transition
        .as_ref()
        .and_then(|transition| transition.request.as_ref())
    else {
        return;
    };
    for (camera, ui_view, anti_alias) in &cameras {
        if camera.order != ORDER
            && camera.hdr == request.hdr
            && let Ok(view) = views.get(ui_view.0)
        {
            // Bevy normally queues this variant when UI nodes return to the 3D camera.
            // Use its shared specialization cache so the cover can stay up until it is ready.
            pipelines.specialize(
                &cache,
                &ui_pipeline,
                UiPipelineKey {
                    target_format: view.target_format,
                    anti_alias: matches!(anti_alias, None | Some(UiAntiAlias::On)),
                },
            );
        }
    }
}

fn select_draw(
    transition: Option<Res<Transition>>,
    pipelines: Res<PipelineCache>,
    mut cameras: ResMut<SortedCameras>,
) {
    // The preparation systems can queue scene pipelines while only the cover
    // draws. The completed scene gets one offscreen draw before it can take over.
    let scene_ready = transition.is_some_and(|transition| transition.warm_scene)
        && pipelines.waiting_pipelines().next().is_none();
    if cameras.0.iter().any(|camera| camera.order == ORDER) && !scene_ready {
        cameras.0.retain(|camera| camera.order == ORDER);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a graphics adapter; software Vulkan is supported"]
    fn settings_ui_matches_the_standard_2d_output() {
        use crate::presentation::render_test_support::{app, capture};
        use bevy::{
            camera::RenderTarget, core_pipeline::Core2d, render::render_resource::TextureFormat,
        };

        let mut app = app(configure_render);
        app.insert_resource(ClearColor(Color::srgb(0.1, 0.3, 0.5)));
        let world = app.world_mut();
        let target = world
            .resource_mut::<Assets<Image>>()
            .add(Image::new_target_texture(
                32,
                32,
                TextureFormat::Rgba8UnormSrgb,
                None,
            ));
        let camera = world
            .spawn((
                Camera2d,
                Msaa::Off,
                RenderTarget::Image(target.clone().into()),
            ))
            .id();
        world.spawn((
            Node {
                width: px(16),
                height: px(16),
                ..default()
            },
            BackgroundColor(Color::srgb(0.6, 0.4, 0.2)),
            UiTargetCamera(camera),
        ));
        let reference = capture(&mut app, target.clone())
            .try_into_dynamic()
            .unwrap()
            .into_rgba8();
        assert_ne!(reference.get_pixel(8, 8), reference.get_pixel(24, 24));

        app.world_mut()
            .entity_mut(camera)
            .insert(CameraRenderGraph::new(SettingsUi));
        let covered = capture(&mut app, target.clone())
            .try_into_dynamic()
            .unwrap()
            .into_rgba8();
        assert_eq!(covered, reference);

        app.world_mut()
            .entity_mut(camera)
            .insert(CameraRenderGraph::new(Core2d));
        let returned = capture(&mut app, target)
            .try_into_dynamic()
            .unwrap()
            .into_rgba8();
        assert_eq!(returned, reference);
    }

    #[test]
    fn settings_camera_keeps_the_window_during_destination_preparation() {
        let mut app = App::new();
        app.init_resource::<Panel>()
            .add_systems(Startup, spawn)
            .add_systems(PostUpdate, route_ui);
        let scene = app
            .world_mut()
            .spawn((Camera::default(), RaceCamera::default(), IsDefaultUiCamera))
            .id();
        app.update();
        let cover = app
            .world_mut()
            .query_filtered::<Entity, With<CoverCamera>>()
            .single(app.world())
            .unwrap();
        assert!(!app.world().get::<Camera>(cover).unwrap().is_active);
        assert_eq!(*app.world().get::<Msaa>(cover).unwrap(), Msaa::Off);

        app.world_mut().resource_mut::<Panel>().show();
        app.update();
        assert!(app.world().get::<Camera>(cover).unwrap().is_active);
        assert!(app.world().get::<IsDefaultUiCamera>(cover).is_some());
        assert!(app.world().get::<IsDefaultUiCamera>(scene).is_none());
        assert!(matches!(
            app.world().get::<Camera>(scene).unwrap().output_mode,
            CameraOutputMode::Skip
        ));

        app.world_mut().resource_mut::<Panel>().warm_scene = true;
        app.update();
        assert!(app.world().get::<Camera>(cover).unwrap().is_active);

        app.world_mut().resource_mut::<Panel>().open = false;
        app.update();
        assert!(!app.world().get::<Camera>(cover).unwrap().is_active);
        assert!(app.world().get::<IsDefaultUiCamera>(scene).is_some());
        assert!(matches!(
            app.world().get::<Camera>(scene).unwrap().output_mode,
            CameraOutputMode::Write { .. }
        ));
    }
}
