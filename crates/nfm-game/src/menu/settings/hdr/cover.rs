//! A single-sample UI camera for the HDR experiment.
use super::Transition;
use crate::{menu::settings::Panel, presentation::RaceCamera};
use bevy::{
    camera::{CameraOutputMode, ClearColorConfig, visibility::RenderLayers},
    core_pipeline::schedule::camera_driver,
    prelude::*,
    render::{
        Render, RenderSystems,
        camera::{ExtractedCamera, SortedCameras},
        render_resource::{BlendState, PipelineCache, SpecializedRenderPipelines},
        renderer::RenderGraph,
        view::ExtractedView,
    },
    ui_render::{UiAntiAlias, UiCameraView, UiPipeline, UiPipelineKey},
};

pub(super) const ORDER: isize = 10;

#[derive(Component)]
struct CoverCamera;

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
    app.sub_app_mut(bevy::render::RenderApp)
        .add_systems(Render, queue_scene_ui.in_set(RenderSystems::Queue))
        .add_systems(RenderGraph, select_draw.before(camera_driver));
}

fn spawn(mut commands: Commands) {
    commands.spawn((
        CoverCamera,
        Camera2d,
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
    let cover_active = panel.open || transition.is_some_and(|transition| transition.needs_cover());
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
