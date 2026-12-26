//! Specialize race pipelines on the covered preview using Bevy's usual queues.
use super::{PreviewGraphics, RenderPreparation};
use crate::presentation::{CarVisual, effects, navigation::ArrowMaterial};
use bevy::{
    camera::visibility::{NoFrustumCulling, VisibilitySystems},
    light::NotShadowCaster,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        render_resource::{PipelineCache, SpecializedRenderPipelines},
        view::ExtractedView,
    },
    ui_render::{UiCameraView, UiMaterialPipeline, ui_material::UiMaterialKey},
};

pub(super) fn install(app: &mut App) {
    let Some(render) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render.add_systems(
        Render,
        arrow
            .in_set(RenderSystems::Queue)
            .run_if(resource_exists::<RenderPreparation>),
    );
    install_preview(app);
}

fn install_preview(app: &mut App) {
    app.add_systems(
        PostUpdate,
        (
            (prepare_casters, prepare_puff).run_if(resource_exists_and_changed::<PreviewGraphics>),
            clear.run_if(resource_removed::<PreviewGraphics>),
        )
            .before(VisibilitySystems::CheckVisibility),
    );
}

#[derive(Component)]
struct WarmCaster;
#[derive(Component)]
struct WarmPuff;

fn clear(
    mut commands: Commands,
    warmed: Query<Entity, With<WarmCaster>>,
    puffs: Query<Entity, With<WarmPuff>>,
) {
    for entity in &warmed {
        commands
            .entity(entity)
            .remove::<(NoFrustumCulling, WarmCaster)>();
    }
    for entity in &puffs {
        commands.entity(entity).despawn();
    }
}

type CulledShadowCaster = (
    With<Mesh3d>,
    Without<NotShadowCaster>,
    Without<NoFrustumCulling>,
);

fn prepare_casters(
    mut commands: Commands,
    preview: Res<PreviewGraphics>,
    cars: Query<(Entity, &ChildOf), With<CarVisual>>,
    children: Query<&Children>,
    casters: Query<(), CulledShadowCaster>,
) {
    // The wide menu camera puts the car outside the sun's short shadow cascade.
    // Include its actual meshes so Bevy specializes the same depth passes as on the grid.
    for (car, parent) in &cars {
        if parent.parent() != preview.1 {
            continue;
        }
        for entity in children.iter_descendants(car) {
            if casters.contains(entity) {
                commands
                    .entity(entity)
                    .insert((WarmCaster, NoFrustumCulling));
            }
        }
    }
}

fn prepare_puff(
    mut commands: Commands,
    preview: Res<PreviewGraphics>,
    puffs: Query<Entity, With<WarmPuff>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if puffs.is_empty() {
        commands.spawn((
            WarmPuff,
            Mesh3d(meshes.add(effects::puff_mesh())),
            MeshMaterial3d(materials.add(effects::translucent(Color::NONE))),
            NotShadowCaster,
            NoFrustumCulling,
            ChildOf(preview.1),
        ));
    }
}

fn arrow(
    preparation: Res<RenderPreparation>,
    cameras: Query<&UiCameraView>,
    views: Query<&ExtractedView>,
    pipeline: Res<UiMaterialPipeline<ArrowMaterial>>,
    mut specializations: ResMut<SpecializedRenderPipelines<UiMaterialPipeline<ArrowMaterial>>>,
    cache: Res<PipelineCache>,
) {
    if !preparation.preview {
        return;
    }
    for camera in &cameras {
        if let Ok(view) = views.get(camera.0) {
            specializations.specialize(
                &cache,
                &pipeline,
                UiMaterialKey {
                    target_format: view.target_format,
                    bind_group_data: (),
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presentation::startup::PendingPresentation;
    use nfm_sim::race::PlayerId;

    #[test]
    fn preview_restores_culling_and_removes_only_its_own_effects() {
        let mut app = App::new();
        app.init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>();
        install_preview(&mut app);
        let world = app.world_mut();
        let stage = world.spawn_empty().id();
        let car = world.spawn((CarVisual(PlayerId(0)), ChildOf(stage))).id();
        let body = world.spawn((Mesh3d::default(), ChildOf(car))).id();
        let fixed = world
            .spawn((Mesh3d::default(), NoFrustumCulling, ChildOf(car)))
            .id();
        let skipped = world
            .spawn((Mesh3d::default(), NotShadowCaster, ChildOf(car)))
            .id();
        let track = world.spawn((Mesh3d::default(), ChildOf(stage))).id();
        let mut puffs = world.query_filtered::<Entity, With<WarmPuff>>();
        world.insert_resource(PreviewGraphics(PendingPresentation::default(), stage));
        app.update();
        app.update();
        let world = app.world();
        assert_eq!(puffs.iter(world).count(), 1);
        assert!(world.entity(body).contains::<NoFrustumCulling>());
        assert!(!world.entity(skipped).contains::<NoFrustumCulling>());
        assert!(!world.entity(track).contains::<NoFrustumCulling>());

        app.world_mut().remove_resource::<PreviewGraphics>();
        app.update();
        let world = app.world();
        assert_eq!(puffs.iter(world).count(), 0);
        assert!(!world.entity(body).contains::<NoFrustumCulling>());
        assert!(world.entity(fixed).contains::<NoFrustumCulling>());
    }
}
