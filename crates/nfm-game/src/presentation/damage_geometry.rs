//! CPU mesh construction is asynchronous; only asset/visibility commits touch the main world.
use super::{CarSurface, ModelSurface, VisualModel, car_mesh};
use bevy::{
    prelude::*,
    tasks::{AsyncComputeTaskPool, futures::check_ready},
};
use nfm_sim::{definition::RaceDefinition, model::Polygon, race::CarSnapshot};
use std::sync::Arc;

pub(super) struct Prepared {
    polygons: Arc<[Polygon]>,
    meshes: [Mesh; ModelSurface::COUNT],
}

pub(super) fn update(
    model: &mut VisualModel,
    car: &CarSnapshot,
    definition: &RaceDefinition,
    meshes: &mut Assets<Mesh>,
    surfaces: &mut Query<(&Mesh3d, &mut Visibility), With<CarSurface>>,
) {
    if let Some(prepared) = model.pending.as_mut().and_then(check_ready) {
        model.pending = None;
        for (surface, replacement) in ModelSurface::ALL.into_iter().zip(prepared.meshes) {
            let Some(handle) = &model.meshes[surface as usize] else {
                continue;
            };
            let visible = replacement.count_vertices() > 0;
            for (mesh, mut visibility) in surfaces.iter_mut() {
                if mesh.0 == *handle {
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
    }
    if model.pending.is_some() || Arc::ptr_eq(&model.polygons, &car.body.polygons) {
        return;
    }
    if model.polygons == car.body.polygons {
        model.polygons = car.body.polygons.clone();
        return;
    }
    let polygons = car.body.polygons.clone();
    let original = definition.cars()[usize::from(car.id.0)].clone();
    let paint = definition.paint(car.id);
    // At most one job per visual car. Further damage coalesces to the newest
    // geometry after this job finishes; no simulation input is ever coalesced.
    model.pending = Some(AsyncComputeTaskPool::get().spawn(async move {
        let meshes = ModelSurface::ALL
            .map(|surface| car_mesh(&polygons, Some(paint), surface, original.model().polygons()));
        Prepared { polygons, meshes }
    }));
}
