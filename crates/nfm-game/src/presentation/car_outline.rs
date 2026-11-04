//! Authored face boundaries in the ordinary car surface pass, never triangle wireframes.
use bevy::{
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};

pub(crate) type CarMaterial = ExtendedMaterial<StandardMaterial, CarOutline>;

#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
pub(crate) struct CarOutline {
    // Logical inset width, framebuffer scale, lit-edge switch, reserved.
    #[uniform(100)]
    pub settings: Vec4,
}
impl Default for CarOutline {
    fn default() -> Self {
        Self {
            settings: Vec4::new(1.25, 1.0, 0.0, 0.0),
        }
    }
}
impl MaterialExtension for CarOutline {
    fn fragment_shader() -> ShaderRef {
        "embedded://nfm_game/presentation/car_outline.wesl".into()
    }
}

pub(super) fn install(app: &mut App) {
    if app
        .world()
        .contains_resource::<Assets<bevy::shader::Shader>>()
    {
        // MaterialPlugin requests its shader during build; embed it before that request.
        bevy::shader::load_shader_library!(app, "car_outline.wesl");
        app.add_plugins(MaterialPlugin::<CarMaterial>::default());
    }
    app.init_resource::<Assets<CarMaterial>>();
}

/// The barycentric component opposite an edge is zero on that edge. Only
/// consecutive authored indices form an outline; triangulation diagonals do not.
pub(super) fn edge_mask(triangle: [usize; 3], vertices: usize, enabled: bool) -> u8 {
    if !enabled {
        return 0;
    }
    let adjacent = |a: usize, b: usize| (a + 1) % vertices == b || (b + 1) % vertices == a;
    let mut mask = 0_u8;
    for (axis, (a, b)) in [
        (triangle[1], triangle[2]),
        (triangle[2], triangle[0]),
        (triangle[0], triangle[1]),
    ]
    .into_iter()
    .enumerate()
    {
        if adjacent(a, b) {
            mask |= 1 << axis;
        }
    }
    mask
}

#[cfg(test)]
mod render_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presentation::{ModelSurface, car_mesh, triangulate_polygon};
    use bevy::mesh::VertexAttributeValues;
    use nfm_sim::model::Polygon;

    #[test]
    fn embedded_outline_loads_before_material_use_without_a_renderer() {
        use bevy::{
            asset::LoadState,
            shader::{Shader, ShaderLoader},
        };
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()))
            .init_asset::<Shader>()
            .init_asset_loader::<ShaderLoader>()
            .init_asset::<Mesh>();
        install(&mut app);
        assert!(app.is_plugin_added::<MaterialPlugin<CarMaterial>>());
        let ShaderRef::Path(path) = CarOutline::fragment_shader() else {
            panic!("outline must refer to its embedded shader");
        };
        let handle = app.world().resource::<AssetServer>().load::<Shader>(path);
        for _ in 0..200 {
            app.update();
            match app
                .world()
                .resource::<AssetServer>()
                .load_state(handle.id())
            {
                LoadState::Loaded => return,
                LoadState::Failed(error) => panic!("embedded outline failed: {error}"),
                _ => std::thread::sleep(std::time::Duration::from_millis(5)),
            }
        }
        panic!("embedded outline did not load");
    }

    #[test]
    fn quad_and_concave_panel_masks_cover_each_authored_edge_once() {
        for vertices in [
            vec![[0, 0, 0], [200, 0, 0], [200, 200, 0], [0, 200, 0]],
            vec![
                [0, 0, 0],
                [200, 0, 0],
                [200, 100, 0],
                [100, 100, 0],
                [100, 200, 0],
                [0, 200, 0],
            ],
        ] {
            let mut polygon = Polygon {
                vertices,
                color: [200; 3],
                material: default(),
                paint: default(),
                light: default(),
                surface: default(),
            };
            let triangles = triangulate_polygon(&polygon);
            let mut edges = std::collections::BTreeSet::new();
            for triangle in &triangles {
                let mask = edge_mask(*triangle, polygon.vertices.len(), true);
                for (axis, (a, b)) in [
                    (triangle[1], triangle[2]),
                    (triangle[2], triangle[0]),
                    (triangle[0], triangle[1]),
                ]
                .into_iter()
                .enumerate()
                {
                    if mask & (1 << axis) != 0 {
                        assert!(edges.insert((a.min(b), a.max(b))));
                    }
                }
            }
            let expected = (0..polygon.vertices.len())
                .map(|a| {
                    let b = (a + 1) % polygon.vertices.len();
                    (a.min(b), a.max(b))
                })
                .collect();
            assert_eq!(edges, expected);
            polygon.surface.outline = false;
            let mesh = car_mesh(&[polygon], None, ModelSurface::Opaque, &[]);
            let Some(VertexAttributeValues::Float32x2(masks)) =
                mesh.attribute(Mesh::ATTRIBUTE_UV_1)
            else {
                panic!("missing outline metadata");
            };
            assert_eq!(masks.len(), triangles.len() * 3);
            assert!(masks.iter().flatten().all(|v| v.abs() < f32::EPSILON));
        }
    }
}
