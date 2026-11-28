//! Relief vertices are static. Camera changes only replace the painter-order indices.

use super::Ordered;
use bevy::{
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderApp, RenderSystems,
        mesh::{RenderMesh, allocator::MeshAllocator},
        render_asset::prepare_assets,
        render_resource::{BufferId, BufferSize},
        renderer::RenderQueue,
    },
};
use std::collections::HashMap;

const INDEX_BYTES: usize = size_of::<u32>();

#[derive(Resource, Default)]
struct Orders(HashMap<Entity, Order>);

struct Order {
    mesh: AssetId<Mesh>,
    indices: Vec<u32>,
    index_count: usize,
    uploaded: Option<(BufferId, u32)>,
}

pub(super) fn install(app: &mut App) {
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render
            .init_resource::<Orders>()
            .add_systems(ExtractSchedule, extract)
            .add_systems(
                Render,
                upload
                    .in_set(RenderSystems::PrepareAssets)
                    .after(prepare_assets::<RenderMesh>),
            );
    }
}

fn extract(batches: Extract<Query<(Entity, &Ordered)>>, mut orders: ResMut<Orders>) {
    orders.0.retain(|entity, _| batches.contains(*entity));
    for (entity, batch) in &batches {
        let order = orders.0.entry(entity).or_insert_with(|| Order {
            mesh: batch.mesh.id(),
            indices: Vec::new(),
            index_count: batch.index_count,
            uploaded: None,
        });
        if order.indices != batch.current {
            order.indices.clone_from(&batch.current);
            order.uploaded = None;
        }
    }
}

fn upload(mut orders: ResMut<Orders>, allocator: Res<MeshAllocator>, queue: Res<RenderQueue>) {
    for order in orders.0.values_mut() {
        let Some(slice) = allocator.mesh_index_slice(&order.mesh) else {
            order.uploaded = None;
            continue;
        };
        let location = (slice.buffer.id(), slice.range.start);
        if order.uploaded == Some(location) {
            continue;
        }
        let Some(len) = BufferSize::new((order.index_count * INDEX_BYTES) as u64) else {
            continue;
        };
        let Some(mut data) = queue.write_buffer_with(
            slice.buffer,
            u64::from(slice.range.start) * INDEX_BYTES as u64,
            len,
        ) else {
            continue;
        };
        for (slot, index) in order.indices.iter().enumerate() {
            data.slice(slot * INDEX_BYTES..(slot + 1) * INDEX_BYTES)
                .copy_from_slice(&index.to_ne_bytes());
        }
        // Bevy draws the static mesh's full index count. Zero indices form
        // degenerate triangles for decoration omitted by the overview view.
        data.slice(order.indices.len() * INDEX_BYTES..).fill(0);
        order.uploaded = Some(location);
    }
}
