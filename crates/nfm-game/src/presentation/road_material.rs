//! Coplanar painter artwork needs polygon offset, not lifted road geometry.
use bevy::{
    ecs::system::SystemParam,
    mesh::MeshVertexBufferLayoutRef,
    pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline},
    prelude::*,
    render::render_resource::{
        AsBindGroup, DepthBiasState, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    },
};

pub(crate) type StageMaterial = ExtendedMaterial<StandardMaterial, RoadDepth>;

/// The stage's material families, shared by menu previews and race rendering.
#[derive(SystemParam)]
pub(crate) struct StageMaterialAssets<'w> {
    pub surfaces: ResMut<'w, Assets<StageMaterial>>,
    pub relief: ResMut<'w, Assets<super::ground_relief::GroundReliefMaterial>>,
}

// The base material's depth-bias key already distinguishes the authored layers.
// The extension needs no shader, GPU uniform or extra bind-group entries.
#[derive(Asset, AsBindGroup, TypePath, Clone, Default, Debug)]
pub(crate) struct RoadDepth {}

impl MaterialExtension for RoadDepth {
    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            polygon_offset(&mut depth.bias);
        }
        Ok(())
    }
}

pub(super) fn layer_depth_bias(layer: u16) -> f32 {
    f32::from(layer) * 4.0
}

#[expect(
    clippy::cast_precision_loss,
    reason = "Stage bias is a u16 layer scaled by four, exactly representable in f32"
)]
pub(super) fn polygon_offset(bias: &mut DepthBiasState) {
    // Constant float-depth bias depends on each primitive's depth exponent;
    // different-sized road and marking triangles do not receive equal offsets.
    // Coplanar faces share a depth slope, so a tenth of a pixel's depth change
    // per layer supplies stable relative ordering, including grazing views.
    bias.slope_scale = bias.constant as f32 / 4.0 * 0.1;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn road_and_paint_keep_depth_order_with_different_primitive_precision() {
        // A broad road triangle has a nearer vertex and coarser float-depth
        // ULP than the small marking it contains. Constant-only layer bias
        // reverses the intended order even though both faces are coplanar.
        let road_ulp = f64::from(f32::EPSILON) * 0.125;
        let paint_ulp = road_ulp / 8.0;
        let slope = 0.000_01;
        let mut road = DepthBiasState {
            constant: 4,
            ..default()
        };
        let mut paint = DepthBiasState {
            constant: 8,
            ..default()
        };
        let offset = |bias: &DepthBiasState, ulp: f64| {
            f64::from(bias.constant) * ulp + f64::from(bias.slope_scale) * slope
        };
        assert!(offset(&road, road_ulp) > offset(&paint, paint_ulp));
        polygon_offset(&mut road);
        polygon_offset(&mut paint);
        assert!(offset(&paint, paint_ulp) > offset(&road, road_ulp));
        let mut base = DepthBiasState::default();
        polygon_offset(&mut base);
        assert_eq!(base, DepthBiasState::default());
    }
}
