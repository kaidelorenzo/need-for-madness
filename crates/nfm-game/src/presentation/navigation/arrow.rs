//! A filled horizontal-plane arrow, perspective projected inside an ordinary UI node.
//! Java uses the same idea: xtGraphics.arrow rotates seven x/z vertices, then xs/ys.
//! <https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/xtGraphics.java#L8614>
use bevy::{prelude::*, render::render_resource::AsBindGroup, shader::ShaderRef};

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub(crate) struct Material {
    #[uniform(0)]
    pub(super) color: LinearRgba,
    // sin/cos of camera-relative bearing. Size never depends on target distance.
    #[uniform(0)]
    direction: Vec4,
}
impl Material {
    pub(super) fn new(color: Color, bearing: f32) -> Self {
        let (sin, cos) = bearing.sin_cos();
        Self {
            color: color.to_linear(),
            direction: Vec4::new(sin, cos, 0.0, 0.0),
        }
    }
}
impl UiMaterial for Material {
    fn fragment_shader() -> ShaderRef {
        "embedded://nfm_game/presentation/navigation/arrow.wesl".into()
    }
}
pub(super) fn install(app: &mut App) {
    if app.world().contains_resource::<Assets<Shader>>() {
        bevy::shader::load_shader_library!(app, "arrow.wesl");
        app.add_plugins(UiMaterialPlugin::<Material>::default());
    }
    app.init_resource::<Assets<Material>>();
}

#[cfg(test)]
mod render_tests;
