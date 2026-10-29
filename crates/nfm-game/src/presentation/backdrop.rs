//! Java's reduced-camera backdrop coordinates expanded into ordinary world
//! geometry: `d * P - C = d * (P - C/d)`. One camera and normal depth testing
//! therefore reproduce the source parallax without camera-following clouds.
use super::{LEGACY_SCALE, OverviewScenery, triangulate_polygon};
use bevy::{asset::RenderAssetUsages, mesh::PrimitiveTopology, prelude::*};
use nfm_sim::{
    model::{Polygon, PolygonMaterial},
    race::Track,
    scenery,
};

pub(super) fn spawn(
    commands: &mut ChildSpawnerCommands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    track: &Track,
) {
    let bounds = bounds(track);
    let mut clouds = Geometry::default();
    let center = [
        (bounds[0] as f32 + bounds[1] as f32) / 40.0,
        (bounds[2] as f32 + bounds[3] as f32) / 40.0,
    ];
    for cloud in scenery::clouds(
        track.scenery.mountain_seed ^ 0x434c_4f55,
        bounds,
        track.atmosphere.clouds,
        track.sky,
        track.atmosphere.cloud_sky_blend,
        track.scenery.color_snap,
    ) {
        let height = track.atmosphere.cloud_height;
        let distance = Vec3::new(
            cloud.center[0] as f32 - center[0],
            height as f32,
            cloud.center[1] as f32 - center[1],
        )
        .length();
        if distance >= track.atmosphere.fade_from.min(8000) as f32 * 4.5 {
            continue;
        }
        let transform = |p: [i32; 3]| {
            layer_position(
                [
                    p[0] as f32 + cloud.center[0] as f32,
                    p[1] as f32 + height as f32,
                    p[2] as f32 + cloud.center[1] as f32,
                ],
                20.0,
            )
        };
        clouds.face(
            &cloud.rings[0],
            cloud_color(cloud.underside, distance, track),
            transform,
        );
        for ring in 0..2 {
            for face in 0..6 {
                let k = face * 2;
                let vertices = [
                    cloud.rings[ring][k],
                    cloud.rings[ring][(k + 1) % 12],
                    cloud.rings[ring][(k + 2) % 12],
                    cloud.rings[ring + 1][(k + 2) % 12],
                    cloud.rings[ring + 1][(k + 1) % 12],
                    cloud.rings[ring + 1][k],
                ];
                clouds.face(
                    &vertices,
                    cloud_color(cloud.colors[ring][face], distance, track),
                    transform,
                );
            }
        }
    }
    clouds.spawn(commands, meshes, materials, "Cloud backdrop");

    if track.objects.is_empty() {
        return;
    }
    let mut mountains = Geometry::default();
    // Match Medium.newmountains' integer division and rotation pivot exactly.
    let cx = ((i64::from(bounds[0]) + i64::from(bounds[1])) / 60) as f32;
    let cz = ((i64::from(bounds[2]) + i64::from(bounds[3])) / 60) as f32;
    let span = ((i64::from(bounds[1]) - i64::from(bounds[0]))
        .max(i64::from(bounds[3]) - i64::from(bounds[2]))
        / 60) as f32;
    for mountain in scenery::mountain_strips(track.scenery.mountain_seed, track.scenery.color_snap)
    {
        let position = |x: i32, y: i32| {
            let (sin, cos) = (mountain.angle_degrees as f32).to_radians().sin_cos();
            [
                cx + (x as f32 - cx) * cos - (span + mountain.distance as f32) * sin,
                y as f32,
                cz + (x as f32 - cx) * sin + (span + mountain.distance as f32) * cos,
            ]
        };
        let sample = position(mountain.ridge[mountain.ridge.len() / 4][0], 0);
        let distance = Vec2::new(sample[0] - cx, sample[2] - cz).length();
        for k in 0..mountain.ridge.len() - 1 {
            let Some(color) = mountain_color(mountain.colors[k], distance, track) else {
                continue;
            };
            // The generated ridge is a height relative to Medium.ground=250;
            // the lower row is ground-70, not a second ridge at road height.
            let vertices = [
                [mountain.ridge[k][0], mountain.ridge[k][1] + 250, 0],
                [mountain.ridge[k + 1][0], mountain.ridge[k + 1][1] + 250, 0],
                [mountain.base_x[k + 1], 180, 0],
                [mountain.base_x[k], 180, 0],
            ];
            mountains.face(&vertices, color, |p| {
                layer_position(position(p[0], p[1]), 30.0)
            });
        }
    }
    mountains.spawn(commands, meshes, materials, "Mountain backdrop");
}

fn bounds(track: &Track) -> [i32; 4] {
    let mut result = [0; 4];
    for (index, slot) in result.iter_mut().enumerate() {
        let axis = if index < 2 { 0 } else { 2 };
        let positions = track.objects.iter().map(|o| o.position[axis]);
        let fallback = if index % 2 == 0 {
            positions.min()
        } else {
            positions.max()
        };
        *slot = track.scenery.boundaries[index]
            .or(fallback)
            .unwrap_or(if index % 2 == 0 { -10000 } else { 10000 });
    }
    if result[0] > result[1] {
        result.swap(0, 1);
    }
    if result[2] > result[3] {
        result.swap(2, 3);
    }
    result
}

fn layer_position([x, y, z]: [f32; 3], dilation: f32) -> [f32; 3] {
    [
        x * dilation * LEGACY_SCALE,
        (250.0 - y * dilation) * LEGACY_SCALE,
        -z * dilation * LEGACY_SCALE,
    ]
}

// Backdrops have their own distance scale. Baking their source palette at the
// track center avoids applying road-distance fog to scenery kilometres away.
// Camera-dependent fog/altitude variation is intentionally not baked into physics.
fn cloud_color(mut color: [u8; 3], distance: f32, track: &Track) -> [u8; 3] {
    let fog = scenery::snapped_color(track.atmosphere.fog, track.scenery.color_snap);
    let density = (u32::from(track.atmosphere.density) * 2 + 1).clamp(1, 30);
    for band in 1..=16 {
        if distance > (track.atmosphere.fade_from.min(8000) / 2 * (band + 1)) as f32 {
            color = std::array::from_fn(|c| {
                u8::try_from((u32::from(color[c]) * density + u32::from(fog[c])) / (density + 1))
                    .expect("weighted byte color stays in range")
            });
        }
    }
    color
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Retain Java narrowing of a positive weighted byte-color average"
)]
fn mountain_color(color: [u8; 3], distance: f32, track: &Track) -> Option<[u8; 3]> {
    let blend =
        distance / 2500.0 + (8000 - track.atmosphere.fade_from.min(8000)) as f32 / 1000.0 - 2.0;
    if !(0.0..10.0).contains(&blend) {
        return None;
    }
    let blend = blend.max(3.5);
    let ground = scenery::snapped_color(track.ground, track.scenery.color_snap);
    let sky = scenery::snapped_color(track.sky, track.scenery.color_snap);
    let fog = scenery::snapped_color(track.atmosphere.fog, track.scenery.color_snap);
    Some(std::array::from_fn(|c| {
        ((f32::from(color[c])
            + f32::from(ground[c])
            + f32::from(sky[c]) * blend
            + f32::from(fog[c]) * blend)
            / (2.0 + blend * 2.0)) as u8
    }))
}

#[derive(Default)]
struct Geometry {
    positions: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
}
impl Geometry {
    fn face(
        &mut self,
        vertices: &[[i32; 3]],
        color: [u8; 3],
        transform: impl Fn([i32; 3]) -> [f32; 3],
    ) {
        let polygon = Polygon {
            vertices: vertices.to_vec(),
            color,
            material: PolygonMaterial::Opaque,
            paint: default(),
            light: default(),
            surface: default(),
        };
        let color = Color::srgb_u8(color[0], color[1], color[2])
            .to_linear()
            .to_f32_array();
        for triangle in triangulate_polygon(&polygon) {
            for k in triangle {
                self.positions.push(transform(vertices[k]));
                self.colors.push(color);
            }
        }
    }
    fn spawn(
        self,
        commands: &mut ChildSpawnerCommands,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
        name: &'static str,
    ) {
        if self.positions.is_empty() {
            return;
        }
        let mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_computed_normals();
        commands.spawn((
            Name::new(name),
            OverviewScenery,
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(materials.add(StandardMaterial {
                unlit: true,
                fog_enabled: false,
                cull_mode: None,
                ..default()
            })),
            bevy::light::NotShadowCaster,
            bevy::light::NotShadowReceiver,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presentation::SCENERY_FAR_PLANE;
    #[test]
    fn original_stage_builds_two_finite_opaque_backdrop_meshes() {
        use bevy::mesh::VertexAttributeValues;
        let track = nfm_content::Catalog::embedded().stage("1").unwrap();
        let mut app = App::new();
        app.init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .insert_resource(track)
            .add_systems(
                Startup,
                |mut commands: Commands,
                 mut meshes: ResMut<Assets<Mesh>>,
                 mut materials: ResMut<Assets<StandardMaterial>>,
                 track: Res<Track>| {
                    commands
                        .spawn((Transform::default(), Visibility::default()))
                        .with_children(|children| {
                            spawn(children, &mut meshes, &mut materials, &track);
                        });
                },
            );
        app.update();
        let entities: Vec<_> = app
            .world_mut()
            .query::<(&Name, &Mesh3d, &MeshMaterial3d<StandardMaterial>)>()
            .iter(app.world())
            .map(|(name, mesh, material)| {
                (name.as_str().to_owned(), mesh.0.clone(), material.0.clone())
            })
            .collect();
        assert_eq!(entities.len(), 2);
        for (name, mesh, material) in entities {
            let material = app
                .world()
                .resource::<Assets<StandardMaterial>>()
                .get(&material)
                .unwrap();
            assert!(material.unlit && !material.fog_enabled);
            assert_eq!(material.alpha_mode, AlphaMode::Opaque);
            let mesh = app.world().resource::<Assets<Mesh>>().get(&mesh).unwrap();
            let Some(VertexAttributeValues::Float32x3(positions)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!("missing positions");
            };
            assert_ne!(positions.as_slice(), [] as [[f32; 3]; 0]);
            assert_eq!(positions.len() % 3, 0);
            assert!(positions.iter().flatten().all(|value| value.is_finite()));
            assert_eq!(
                mesh.attribute(Mesh::ATTRIBUTE_COLOR).unwrap().len(),
                positions.len()
            );
            assert!(
                positions
                    .iter()
                    .all(|p| Vec3::from_array(*p).length() < SCENERY_FAR_PLANE)
            );
            if name == "Cloud backdrop" {
                assert!(
                    positions.iter().all(|p| p[1] > 100.0),
                    "clouds must remain high above the track"
                );
            } else {
                assert!(
                    positions
                        .iter()
                        .all(|p| Vec2::new(p[0], p[2]).length() > 2000.0),
                    "mountains must stay kilometres beyond the circuit"
                );
                // Extracted Medium.newmountains for stage 1: the first peak is
                // (-16744, -307, -7760) in the source's 1:30 layer. The modern
                // renderer keeps fractional rotation instead of narrowing each
                // source coordinate, hence at most one layer unit of error.
                let java_peak = Vec3::from_array(layer_position([-16744.0, -307.0, -7760.0], 30.0));
                assert!(
                    positions
                        .iter()
                        .any(|p| (Vec3::from_array(*p) - java_peak).abs().max_element() < 0.31),
                    "seeded peak must retain its Java bearing and elevation"
                );
            }
        }
    }
    #[test]
    fn expanded_backdrops_preserve_source_camera_parallax_and_axes() {
        for dilation in [20.0, 30.0] {
            let point = [1234.0, -1062.0, 5678.0];
            let camera = [400.0, -100.0, 700.0];
            let p = layer_position(point, dilation);
            let c = layer_position(camera, 1.0);
            let expected = layer_position(
                std::array::from_fn(|k| point[k] - camera[k] / dilation),
                dilation,
            );
            for axis in 0..3 {
                let constant = if axis == 1 { 250.0 * LEGACY_SCALE } else { 0.0 };
                assert!(((p[axis] - c[axis]) - (expected[axis] - constant)).abs() < 0.001);
            }
        }
    }
    #[test]
    fn boundary_declarations_override_decorative_object_extents() {
        let mut track = Track::default();
        track.scenery.boundaries = [Some(-15200), Some(4000), Some(-8400), Some(39600)];
        assert_eq!(bounds(&track), [-15200, 4000, -8400, 39600]);
    }
}
