//! Camera-dependent source palettes, evaluated on the GPU without rebuilding meshes.
//! [Cloud fog](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Medium.java#L1128)
//! and [mountain tint](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Medium.java#L1476).
use bevy::{
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};
use nfm_sim::{race::Track, scenery::snapped_color};

pub(crate) type BackdropMaterial = ExtendedMaterial<StandardMaterial, BackdropTint>;

#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
pub(crate) struct BackdropTint {
    /// Layer divisor, authored fade distance, source fog weight, mountain switch.
    #[uniform(100)]
    parameters: Vec4,
    #[uniform(100)]
    sky: Vec4,
    #[uniform(100)]
    ground: Vec4,
    #[uniform(100)]
    fog: Vec4,
}
fn byte_color([r, g, b]: [u8; 3]) -> Vec4 {
    Vec4::new(f32::from(r), f32::from(g), f32::from(b), 0.0)
}
impl BackdropTint {
    pub(super) fn clouds(track: &Track) -> Self {
        Self::new(track, 20.0, 0.0)
    }
    pub(super) fn mountains(track: &Track) -> Self {
        Self::new(track, 30.0, 1.0)
    }
    fn new(track: &Track, divisor: f32, mountain: f32) -> Self {
        let snap = track.scenery.color_snap;
        Self {
            parameters: Vec4::new(
                divisor,
                track.atmosphere.fade_from.min(8000) as f32,
                f32::from(track.atmosphere.density)
                    .mul_add(2.0, 1.0)
                    .clamp(1.0, 30.0),
                mountain,
            ),
            sky: byte_color(snapped_color(track.sky, snap)),
            ground: byte_color(snapped_color(track.ground, snap)),
            fog: byte_color(snapped_color(track.atmosphere.fog, snap)),
        }
    }
}
impl MaterialExtension for BackdropTint {
    fn alpha_mode() -> Option<AlphaMode> {
        Some(AlphaMode::Blend)
    }
    fn specialize(
        _pipeline: &bevy::pbr::MaterialExtensionPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        _key: bevy::pbr::MaterialExtensionKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        super::super::ground_relief::opaque_pipeline(descriptor);
        Ok(())
    }
    fn fragment_shader() -> ShaderRef {
        "embedded://nfm_game/presentation/backdrop/tint.wesl".into()
    }
    fn enable_prepass() -> bool {
        // A default prepass cannot reproduce this shader's visibility discard.
        // Omitted scenery must not leave invisible depth occluders behind it.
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
        bevy::shader::load_shader_library!(app, "tint.wesl");
        app.add_plugins(MaterialPlugin::<BackdropMaterial>::default());
    }
    app.init_resource::<Assets<BackdropMaterial>>()
        .add_systems(PostUpdate, update_sky);
}
fn update_sky(sky: Option<Res<ClearColor>>, mut materials: ResMut<Assets<BackdropMaterial>>) {
    let Some(sky) = sky.filter(DetectChanges::is_changed) else {
        return;
    };
    let color = sky.0.to_srgba();
    let color = Vec4::new(
        color.red * 255.0,
        color.green * 255.0,
        color.blue * 255.0,
        0.0,
    );
    for (_, material) in materials.iter_mut() {
        material.extension.sky = color;
    }
}

#[cfg(test)]
mod render_tests;
