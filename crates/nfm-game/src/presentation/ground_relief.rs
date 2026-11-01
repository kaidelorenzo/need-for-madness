//! Non-solid ground artwork keeps its relief silhouette, but occludes at its support plane.
use bevy::{
    mesh::MeshVertexBufferLayoutRef,
    pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline},
    prelude::*,
    render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    },
    shader::ShaderRef,
};
use nfm_sim::model::{Model, PolygonMaterial};

pub(crate) type GroundReliefMaterial = ExtendedMaterial<StandardMaterial, GroundRelief>;

#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
pub(crate) struct GroundRelief {
    /// World-space plane equation; batching may combine objects on this plane.
    #[uniform(100)]
    pub plane: Vec4,
}
impl MaterialExtension for GroundRelief {
    fn vertex_shader() -> ShaderRef {
        "embedded://nfm_game/presentation/ground_relief.wesl".into()
    }
    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            super::road_material::polygon_offset(&mut depth.bias);
        }
        Ok(())
    }
    // A geometric prepass or shadow would contradict this artwork's ground depth.
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
}

pub(super) fn install(app: &mut App) {
    if app
        .world()
        .contains_resource::<Assets<bevy::shader::Shader>>()
    {
        bevy::shader::load_shader_library!(app, "ground_relief.wesl");
        app.add_plugins(MaterialPlugin::<GroundReliefMaterial>::default());
    }
    app.init_resource::<Assets<GroundReliefMaterial>>();
}

/// All authored collision patches must agree on a flat, zero-thickness plane.
/// This excludes ramps, walls, raised solid terrain and models without collision
/// metadata. Faces also require RAD road/ground hints, excluding unrelated
/// thin scenery. No asset name or roughness value determines rendering policy.
/// Java instead used object-wide painter distance weights:
/// <https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/ContO.java#L1450>.
pub(super) fn support_plane(model: &Model) -> Option<i32> {
    let plane = model.trackers().first()?.y;
    if !model
        .trackers()
        .iter()
        .all(|patch| patch.y == plane && patch.rady == 0 && patch.xy == 0 && patch.zy == 0)
        || model.polygons().iter().any(|polygon| {
            // RAD road surfaces, rough-ground faces and road paint. Coupled
            // with flat trackers, these exclude unrelated non-solid scenery.
            let ground_art =
                polygon.surface.road || matches!(polygon.surface.legacy_shading, -7 | -15 | 150);
            !ground_art
                || polygon.material != PolygonMaterial::Opaque
                || polygon.light != nfm_sim::model::LightChannel::None
        })
    {
        return None;
    }
    // Already-flat artwork uses the ordinary coplanar layer material.
    model
        .polygons()
        .iter()
        .flat_map(|p| &p.vertices)
        .any(|vertex| vertex[1] != plane)
        .then_some(plane)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_solid_relief_is_distinguished_from_flat_artwork_and_solid_ramps() {
        for source in [
            include_str!("../../../../assets/models/bumproad.rad"),
            include_str!("../../../../assets/models/sideoff.rad"),
            include_str!("../../../../assets/models/bsideoff.rad"),
        ] {
            let model = Model::parse_object(source).unwrap();
            assert_eq!(support_plane(&model), Some(0));
        }
        for source in [
            include_str!("../../../../assets/models/road.rad"),
            include_str!("../../../../assets/models/offbump.rad"),
            include_str!("../../../../assets/models/takeoff.rad"),
        ] {
            assert_eq!(support_plane(&Model::parse_object(source).unwrap()), None);
        }
    }

    #[test]
    fn relief_requires_explicit_agreeing_collision_planes_and_opaque_artwork() {
        let source = "road()\ntracks(2)\n<track>\nty(20)\n</track>\n<track>\nty(20)\n</track>\n<p>\nc(20,30,40)\np(0,0,0)\np(100,10,0)\np(0,0,100)\n</p>";
        assert_eq!(
            support_plane(&Model::parse_object(source).unwrap()),
            Some(20)
        );
        for unsupported in [
            source.replace("road()\n", ""),
            source.replacen("ty(20)", "ty(21)", 1),
            source.replacen("ty(20)", "ty(20)\nrady(5)", 1),
            source.replacen("ty(20)", "ty(20)\nxy(10)", 1),
            source.replace("c(20,30,40)", "c(20,30,40)\nglass"),
            source.replace("<p>", "<p>\nlightF"),
        ] {
            assert_eq!(
                support_plane(&Model::parse_object(&unsupported).unwrap()),
                None,
                "unsupported ground metadata: {unsupported}"
            );
        }
        let no_trackers = source.split("<p>").nth(1).unwrap();
        assert_eq!(
            support_plane(&Model::parse_object(&format!("<p>{no_trackers}")).unwrap()),
            None
        );
    }
}

#[cfg(test)]
mod render_tests;
