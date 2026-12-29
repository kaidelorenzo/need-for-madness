//! Precompute the stage's fixed sunlight and sky fill in linear color space.
//! Each batch owns its mesh. The field and preview fade share one texture.
use super::{StageMaterial, ground_relief::ReliefMaterial};
use bevy::{camera::Exposure, color::ColorToPacked, mesh::VertexAttributeValues, prelude::*};
use nfm_config::TrackLighting;

pub(super) const SUN: Vec3 = Vec3::new(-40.0, 80.0, 30.0);
pub(super) const SUN_LUX: f32 = 10_000.0;

#[derive(Component, Default)]
pub(super) struct Surface {
    // Keep exact originals only while the baked version is installed.
    original: Option<Original>,
}
enum Original {
    Vertices(Vec<[f32; 4]>),
    Texture(Vec<u8>),
}
#[derive(Component)]
pub(super) struct Fade;

struct Light {
    fill: Vec3,
    sun: Vec3,
}
impl Light {
    fn new(sky: &AmbientLight) -> Self {
        let exposure = Exposure::OVERCAST.exposure();
        // Bevy's diffuse environment BRDF scale at roughness one.
        let color = sky.color.to_linear();
        let fill =
            Vec3::new(color.red, color.green, color.blue) * (0.4524 * sky.brightness * exposure);
        Self {
            fill,
            sun: SUN.normalize() * (SUN_LUX * exposure / std::f32::consts::PI),
        }
    }
    fn factor(&self, normal: Vec3) -> Vec3 {
        // Two-sided stage faces have mixed winding. Light the upward side.
        let n = if normal.y < 0.0 { -normal } else { normal };
        self.fill + Vec3::splat(n.dot(self.sun).max(0.0))
    }
    fn texture(&self, pixels: &mut [u8]) {
        let light = self.factor(Vec3::Y);
        let table: Vec<_> = (0..=255)
            .map(|v| {
                let c = Color::srgb_u8(v, v, v).to_linear().red;
                Color::linear_rgb(light.x * c, light.y * c, light.z * c)
                    .to_srgba()
                    .to_u8_array()
            })
            .collect();
        for pixel in pixels.as_chunks_mut::<4>().0 {
            for i in 0..3 {
                pixel[i] = table[usize::from(pixel[i])][i];
            }
        }
    }
}

impl Surface {
    fn vertices(&mut self, mesh: &mut Mesh, light: &Light) {
        if let Some(Original::Vertices(colors)) = self.original.take() {
            mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
            return;
        }
        let Some(VertexAttributeValues::Float32x4(colors)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR)
        else {
            return;
        };
        let Some(VertexAttributeValues::Float32x3(normals)) =
            mesh.attribute(Mesh::ATTRIBUTE_NORMAL)
        else {
            return;
        };
        let baked = colors
            .iter()
            .zip(normals)
            .map(|(&[r, g, b, a], &n)| {
                (Vec3::new(r, g, b) * light.factor(Vec3::from(n)))
                    .extend(a)
                    .to_array()
            })
            .collect::<Vec<_>>();
        if let Some(VertexAttributeValues::Float32x4(colors)) =
            mesh.attribute_mut(Mesh::ATTRIBUTE_COLOR)
        {
            self.original = Some(Original::Vertices(std::mem::replace(colors, baked)));
        }
    }
    fn texture(&mut self, image: &mut Image, light: &Light) {
        if let Some(Original::Texture(data)) = self.original.take() {
            image.data = Some(data);
        } else if let Some(data) = image.data.as_mut() {
            self.original = Some(Original::Texture(data.clone()));
            light.texture(data);
        }
    }
}

type Materials<'a> = (
    &'a Mesh3d,
    &'a mut Surface,
    Option<&'a MeshMaterial3d<StageMaterial>>,
    Option<&'a MeshMaterial3d<ReliefMaterial>>,
);

#[allow(
    clippy::too_many_arguments,
    reason = "Bevy asset collections for the shared static lighting pass"
)]
pub(super) fn apply(
    settings: Option<Res<crate::menu::settings::Values>>,
    camera: Query<&AmbientLight, With<super::RaceCamera>>,
    added: Query<(), (With<Surface>, Added<Mesh3d>)>,
    mut surfaces: Query<Materials>,
    fades: Query<&MeshMaterial3d<StageMaterial>, With<Fade>>,
    mut materials: ResMut<Assets<StageMaterial>>,
    mut relief: ResMut<Assets<ReliefMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut previous: Local<TrackLighting>,
) {
    let Some(settings) = settings else { return };
    let mode = settings.display.track_lighting;
    if mode == *previous && added.is_empty() {
        return;
    }
    let Ok(sky) = camera.single() else { return };
    *previous = mode;
    let light = Light::new(sky);
    let prelit = mode != TrackLighting::Full;
    for handle in &fades {
        if materials
            .get(handle)
            .is_some_and(|m| m.base.unlit != prelit)
        {
            materials.get_mut(handle).unwrap().base.unlit = prelit;
        }
    }
    for (mesh, mut surface, stage, raised) in &mut surfaces {
        let mut texture = None;
        if let Some(handle) = stage {
            let Some(m) = materials.get(handle) else {
                continue;
            };
            if m.base.unlit || !m.extension.uses_ground_shader() {
                continue;
            }
            texture = m.base.base_color_texture.as_ref().map(Handle::id);
            if m.extension.prelit != prelit {
                materials.get_mut(handle).unwrap().extension.prelit = prelit;
            }
        } else if let Some(handle) = raised
            && relief
                .get(handle)
                .is_some_and(|m| m.extension.prelit != prelit)
        {
            relief.get_mut(handle).unwrap().extension.prelit = prelit;
        }
        if surface.original.is_some() == (mode == TrackLighting::Simplified) {
            continue;
        }
        if let Some(image) = texture {
            if let Some(mut image) = images.get_mut(image) {
                surface.texture(&mut image, &light);
            }
        } else if let Some(mut mesh) = meshes.get_mut(mesh) {
            surface.vertices(&mut mesh, &light);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bake_shades_both_windings_and_restores_vertex_colors() {
        let light = Light {
            fill: Vec3::splat(0.25),
            sun: Vec3::Y * 0.5,
        };
        let source = [1., 0.5, 0.25, 0.5];
        let mut mesh = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![source; 3])
            .with_inserted_attribute(
                Mesh::ATTRIBUTE_NORMAL,
                [Vec3::Y, Vec3::NEG_Y, Vec3::X]
                    .map(|n| n.to_array())
                    .to_vec(),
            );
        let mut surface = Surface::default();
        surface.vertices(&mut mesh, &light);
        let Some(VertexAttributeValues::Float32x4(colors)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR)
        else {
            panic!("missing colors")
        };
        assert_eq!(
            colors,
            &vec![
                [0.75, 0.375, 0.1875, 0.5],
                [0.75, 0.375, 0.1875, 0.5],
                [0.25, 0.125, 0.0625, 0.5]
            ]
        );
        surface.vertices(&mut mesh, &light);
        assert!(
            matches!(mesh.attribute(Mesh::ATTRIBUTE_COLOR), Some(VertexAttributeValues::Float32x4(v)) if v == &vec![source; 3])
        );
    }
}
