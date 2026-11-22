//! CPU mesh construction is asynchronous; only asset/visibility commits touch the main world.
use super::{CarSurface, ModelSurface, VisualModel};
use bevy::{
    prelude::*,
    tasks::{AsyncComputeTaskPool, futures::check_ready},
};
use nfm_sim::{definition::RaceDefinition, model::Polygon, race::CarSnapshot};
use std::sync::Arc;

pub(super) struct Prepared {
    wreck: bool,
    polygons: Arc<[Polygon]>,
    wear: Arc<Vec<nfm_sim::legacy_physics::FaceWear>>,
    meshes: [Mesh; ModelSurface::COUNT],
}

pub(super) fn update(
    model: &mut VisualModel,
    car: &CarSnapshot,
    definition: &RaceDefinition,
    meshes: &mut Assets<Mesh>,
    surfaces: &mut Query<
        (
            &Mesh3d,
            &mut Visibility,
            &mut MeshMaterial3d<super::CarMaterial>,
        ),
        With<CarSurface>,
    >,
    cache: &mut super::CarRenderAssets,
    materials: &mut Assets<super::CarMaterial>,
) {
    let wreck = car.physics.is_destroyed();
    if let Some(prepared) = model.pending.as_mut().and_then(check_ready) {
        model.pending = None;
        // A state transition invalidates the old appearance. Ordinary damage
        // still coalesces, so continuous impacts cannot starve mesh commits.
        let repaired = Arc::ptr_eq(
            &car.body.polygons,
            definition.cars()[usize::from(car.id.0)].model().polygons(),
        );
        if prepared.wreck == wreck
            && (!repaired
                || prepared.polygons == car.body.polygons && prepared.wear == car.physics.face_wear)
        {
            let handles = cache.surface_materials(materials, wreck);
            for (surface, replacement) in ModelSurface::ALL.into_iter().zip(prepared.meshes) {
                let Some(handle) = &model.meshes[surface as usize] else {
                    continue;
                };
                let visible = replacement.count_vertices() > 0;
                for (mesh, mut visibility, mut material) in surfaces.iter_mut() {
                    if mesh.0 == *handle {
                        material.0 = handles[surface as usize].clone();
                        visibility.set_if_neq(if visible {
                            Visibility::Inherited
                        } else {
                            Visibility::Hidden
                        });
                    }
                }
                // Collapsed groups retain their allocation for repairs, without
                // uploading an empty mesh to Bevy's GPU allocator.
                if visible && let Some(mut asset) = meshes.get_mut(handle) {
                    *asset = replacement;
                }
            }
            model.polygons = prepared.polygons;
            model.wear = prepared.wear;
            model.wreck = prepared.wreck;
        }
    }
    if model.pending.is_some()
        || (model.wreck == wreck
            && model.wear == car.physics.face_wear
            && Arc::ptr_eq(&model.polygons, &car.body.polygons))
    {
        return;
    }
    if model.wreck == wreck
        && model.wear == car.physics.face_wear
        && model.polygons == car.body.polygons
    {
        model.polygons = car.body.polygons.clone();
        return;
    }
    let polygons = car.body.polygons.clone();
    let wear = car.physics.face_wear.clone();
    let paint = definition.paint(car.id);
    // At most one job per visual car. Further damage coalesces to the newest
    // geometry after this job finishes; no simulation input is ever coalesced.
    model.pending = Some(AsyncComputeTaskPool::get().spawn(async move {
        let meshes = ModelSurface::ALL.map(|surface| {
            super::model_mesh::car_mesh_with_wreck(&polygons, Some(paint), surface, &wear, wreck)
        });
        Prepared {
            wreck,
            polygons,
            wear,
            meshes,
        }
    }));
}

#[cfg(test)]
mod tests;
