//! Coplanar painter artwork needs polygon offset, not lifted road geometry.
use bevy::{
    mesh::MeshVertexBufferLayoutRef,
    pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline},
    prelude::*,
    render::render_resource::{
        AsBindGroup, DepthBiasState, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    },
};

pub(crate) type StageMaterial = ExtendedMaterial<StandardMaterial, RoadDepth>;

// The base material's depth-bias key already distinguishes the authored layers.
// Early ground shares the standard material bindings even in the shader trial.
#[derive(Asset, AsBindGroup, TypePath, Clone, Default, Debug)]
#[bind_group_data(RoadKey)]
pub(crate) struct RoadDepth {
    pub early: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct RoadKey {
    early: bool,
}
impl From<&RoadDepth> for RoadKey {
    fn from(depth: &RoadDepth) -> Self {
        Self { early: depth.early }
    }
}

impl MaterialExtension for RoadDepth {
    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if key.bind_group_data.early {
            super::ground_relief::opaque_pipeline(descriptor);
            #[cfg(feature = "lightweight-ground")]
            if let Some(fragment) = &mut descriptor.fragment {
                fragment.shader = GROUND_SHADER;
            }
        }
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            polygon_offset(&mut depth.bias);
        }
        Ok(())
    }
}

#[cfg(feature = "lightweight-ground")]
const GROUND_SHADER: Handle<Shader> =
    bevy::asset::uuid_handle!("f731f8a0-fa94-4527-8ef7-fc54cc840ba2");

#[cfg(feature = "lightweight-ground")]
pub(super) fn install(app: &mut App) {
    let shader = Shader::from_wesl(
        include_str!("ground.wesl"),
        "embedded://nfm_game/presentation/ground.wesl",
    );
    app.world_mut()
        .resource_mut::<Assets<Shader>>()
        .insert(GROUND_SHADER.id(), shader)
        .expect("fixed ground shader asset ID");
}

pub(super) fn layer_depth_bias(layer: u16) -> f32 {
    f32::from(layer) * 4.0
}

#[expect(
    clippy::cast_precision_loss,
    reason = "Stage bias is a u16 layer scaled by four, exactly representable in f32"
)]
fn polygon_offset(bias: &mut DepthBiasState) {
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
