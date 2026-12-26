//! Java-compatible decorative ground, precomposed in `Medium.groundpolys`
//! painter order so the GPU shades one ground layer instead of three.
use bevy::{
    asset::RenderAssetUsages,
    image::ImageSampler,
    mesh::PrimitiveTopology,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use nfm_sim::{race::Track, scenery};

const CENTIMETRES_PER_METRE: f64 = 100.0;
// Half-metre texels remain finer than the source painter's ordinary projected
// detail while bounding a stage texture to 16 MiB.
const TARGET_TEXELS_PER_METRE: f64 = 2.0;
const MAX_TEXTURE_EDGE: f64 = 2_048.0;
// The largest possible newpolys radius is below 32 m.
const PATCH_MARGIN_CM: i32 = 4_000;
const PREVIEW_FADE_METRES: f32 = 150.0;
const GROUND_Y: f32 = -0.05;

pub(super) struct Ground {
    pub mesh: Mesh,
    pub image: Image,
    pub preview: Option<PreviewMeshes>,
}

pub(super) struct PreviewMeshes {
    pub field: Mesh,
    pub fade: Mesh,
}

#[derive(Component)]
pub(crate) struct PreviewGround {
    pub(super) field: Entity,
    pub(super) fade: Entity,
    pub(super) preview_mesh: Handle<Mesh>,
    pub(super) race_mesh: Handle<Mesh>,
}

impl PreviewGround {
    pub(crate) fn show_preview(&self, commands: &mut Commands) {
        commands
            .entity(self.field)
            .insert(Mesh3d(self.preview_mesh.clone()));
        commands.entity(self.fade).insert(Visibility::Inherited);
    }

    pub(crate) fn show_race(&self, commands: &mut Commands) {
        commands
            .entity(self.field)
            .insert(Mesh3d(self.race_mesh.clone()));
        commands.entity(self.fade).insert(Visibility::Hidden);
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub(super) fn scenery_ground(track: &Track, preview: bool) -> Ground {
    let field = scenery::ground_polygons(track);
    let min = [
        field.origin[0] - PATCH_MARGIN_CM,
        field.origin[1] - PATCH_MARGIN_CM,
    ];
    let max = [
        field.origin[0]
            + i32::try_from(field.columns).expect("ground columns fit i32") * 1_200
            + PATCH_MARGIN_CM,
        field.origin[1]
            + i32::try_from(field.rows).expect("ground rows fit i32") * 1_200
            + PATCH_MARGIN_CM,
    ];
    let extent_metres = [
        f64::from(max[0] - min[0]) / CENTIMETRES_PER_METRE,
        f64::from(max[1] - min[1]) / CENTIMETRES_PER_METRE,
    ];
    let texels_per_metre = TARGET_TEXELS_PER_METRE
        .min(MAX_TEXTURE_EDGE / extent_metres[0].max(extent_metres[1]).max(1.0));
    let width = (extent_metres[0] * texels_per_metre).ceil().max(1.0) as u32;
    let height = (extent_metres[1] * texels_per_metre).ceil().max(1.0) as u32;
    let mut pixels = vec![0; width as usize * height as usize * 4];
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.copy_from_slice(&[
            field.palette.base[0],
            field.palette.base[1],
            field.palette.base[2],
            255,
        ]);
    }

    // Java completes the entire expanded shoulder pass before its inner pass.
    for inner in [false, true] {
        for x in 0..field.columns {
            for z in 0..field.rows {
                let patch = &field.patches[x + z * field.columns];
                let color = if inner {
                    std::array::from_fn(|channel| {
                        (f32::from(field.palette.patch[channel]) * patch.brightness) as u8
                    })
                } else {
                    std::array::from_fn(|channel| {
                        f32::midpoint(
                            f32::from(field.palette.patch[channel]) * patch.brightness,
                            f32::from(field.palette.base[channel]),
                        ) as u8
                    })
                };
                rasterize(
                    &mut pixels,
                    [width, height],
                    min,
                    texels_per_metre,
                    patch.center,
                    if inner { patch.inner } else { patch.outer },
                    color,
                );
            }
        }
    }

    let mut image = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    // Java drew these polygons without antialiasing. Nearest sampling retains
    // the crisp shape and avoids inventing blended colors at patch boundaries.
    image.sampler = ImageSampler::nearest();
    // The bake follows legacy +Z. In world space its first row is at maximum Z.
    let first = super::world_position([min[0], 250, min[1]]).xz();
    let last = super::world_position([max[0], 250, max[1]]).xz();
    let (min, max) = (first.min(last), first.max(last));
    Ground {
        mesh: ground_mesh(min, max, true),
        image,
        preview: preview.then(|| PreviewMeshes {
            field: ground_mesh(min, max, false),
            fade: preview_fade(min, max),
        }),
    }
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::too_many_arguments
)]
fn rasterize(
    pixels: &mut [u8],
    size: [u32; 2],
    texture_min: [i32; 2],
    texels_per_metre: f64,
    center: [i32; 2],
    outline: [[i32; 2]; 8],
    color: [u8; 3],
) {
    let points = outline.map(|point| {
        [
            f64::from(center[0] + point[0] - texture_min[0]) / CENTIMETRES_PER_METRE
                * texels_per_metre,
            f64::from(center[1] + point[1] - texture_min[1]) / CENTIMETRES_PER_METRE
                * texels_per_metre,
        ]
    });
    let bounds = points.iter().fold(
        [
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ],
        |[min_x, max_x, min_y, max_y], point| {
            [
                min_x.min(point[0]),
                max_x.max(point[0]),
                min_y.min(point[1]),
                max_y.max(point[1]),
            ]
        },
    );
    let min_x = bounds[0].floor().max(0.0) as u32;
    let max_x = bounds[1].ceil().min(f64::from(size[0])) as u32;
    let min_y = bounds[2].floor().max(0.0) as u32;
    let max_y = bounds[3].ceil().min(f64::from(size[1])) as u32;
    for y in min_y..max_y {
        for x in min_x..max_x {
            if contains(&points, [f64::from(x) + 0.5, f64::from(y) + 0.5]) {
                let offset = (y as usize * size[0] as usize + x as usize) * 4;
                pixels[offset..offset + 4].copy_from_slice(&[color[0], color[1], color[2], 255]);
            }
        }
    }
}

fn contains(polygon: &[[f64; 2]; 8], point: [f64; 2]) -> bool {
    let mut inside = false;
    let mut previous = polygon.len() - 1;
    for current in 0..polygon.len() {
        let a = polygon[current];
        let b = polygon[previous];
        if (a[1] > point[1]) != (b[1] > point[1])
            && point[0] < (b[0] - a[0]) * (point[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            inside = !inside;
        }
        previous = current;
    }
    inside
}

fn ground_mesh(min: Vec2, max: Vec2, include_distant_ground: bool) -> Mesh {
    let mut positions = Vec::new();
    let mut uvs = Vec::new();
    quad(&mut positions, &mut uvs, min, max, [[0.0, 1.0], [1.0, 0.0]]);
    if include_distant_ground {
        // Keep the textured field and its four distant quads in one race draw.
        let far_min = min - Vec2::splat(20_000.0);
        let far_max = max + Vec2::splat(20_000.0);
        for (start, end) in [
            (far_min, Vec2::new(min.x, far_max.y)),
            (Vec2::new(max.x, far_min.y), far_max),
            (Vec2::new(min.x, far_min.y), Vec2::new(max.x, min.y)),
            (Vec2::new(min.x, max.y), Vec2::new(max.x, far_max.y)),
        ] {
            quad(&mut positions, &mut uvs, start, end, [[0.0; 2]; 2]);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_computed_normals()
}

fn preview_fade(min: Vec2, max: Vec2) -> Mesh {
    let fade = Vec2::splat(PREVIEW_FADE_METRES);
    let inner = corners(min, max);
    let outer = corners(min - fade, max + fade);
    let mut positions = Vec::with_capacity(24);
    let mut colors = Vec::with_capacity(24);
    for side in 0..4 {
        let next = (side + 1) % 4;
        positions.extend([
            outer[side],
            outer[next],
            inner[next],
            outer[side],
            inner[next],
            inner[side],
        ]);
        colors.extend([0.0, 0.0, 1.0, 0.0, 1.0, 1.0].map(|alpha| [1.0, 1.0, 1.0, alpha]));
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0_f32; 2]; colors.len()])
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_computed_normals()
}

fn corners(min: Vec2, max: Vec2) -> [[f32; 3]; 4] {
    [
        [min.x, GROUND_Y, min.y],
        [min.x, GROUND_Y, max.y],
        [max.x, GROUND_Y, max.y],
        [max.x, GROUND_Y, min.y],
    ]
}

fn quad(
    positions: &mut Vec<[f32; 3]>,
    uvs: &mut Vec<[f32; 2]>,
    min: Vec2,
    max: Vec2,
    uv: [[f32; 2]; 2],
) {
    let [a, b, c, d] = corners(min, max);
    positions.extend([a, b, c, a, c, d]);
    uvs.extend([
        uv[0],
        [uv[0][0], uv[1][1]],
        uv[1],
        uv[0],
        uv[1],
        [uv[1][0], uv[0][1]],
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_ground_bake_is_deterministic_and_single_layer() {
        let first = scenery_ground(&Track::default(), false);
        let second = scenery_ground(&Track::default(), true);
        assert_eq!(first.mesh.count_vertices(), 30);
        assert_eq!(second.mesh.count_vertices(), 30);
        assert!(first.preview.is_none());
        let preview = second.preview.unwrap();
        assert_eq!(preview.field.count_vertices(), 6);
        assert_eq!(preview.fade.count_vertices(), 24);
        assert_eq!(first.image.data, second.image.data);
    }

    #[test]
    fn stage_one_ground_texels_follow_the_track_in_preview_and_race() {
        use bevy::mesh::VertexAttributeValues;
        let track = nfm_content::Catalog::embedded().stage("1").unwrap();
        let ground = scenery_ground(&track, true);
        // Stage 1 extends from -84 to +396 m along legacy Z. Include the
        // generator border, extra grid cell and texture margin on each axis.
        let first = super::super::world_position([-24_000, 250, -17_200]).xz();
        let last = super::super::world_position([14_000, 250, 49_600]).xz();
        for mesh in [&ground.mesh, &ground.preview.as_ref().unwrap().field] {
            let Some(VertexAttributeValues::Float32x3(positions)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!("ground needs positions");
            };
            let Some(VertexAttributeValues::Float32x2(uvs)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0)
            else {
                panic!("ground needs UVs");
            };
            for (&position, &uv) in positions.iter().zip(uvs).take(6) {
                let expected = first + (last - first) * Vec2::from_array(uv);
                assert!(
                    Vec3::from_array(position)
                        .xz()
                        .abs_diff_eq(expected, 0.0001),
                    "UV {uv:?} at {position:?} should map to {expected:?}"
                );
            }
        }
    }

    #[test]
    fn polygon_fill_includes_center_and_excludes_outside() {
        let square = [
            [0.0, 0.0],
            [0.0, 0.0],
            [2.0, 0.0],
            [2.0, 0.0],
            [2.0, 2.0],
            [2.0, 2.0],
            [0.0, 2.0],
            [0.0, 2.0],
        ];
        assert!(contains(&square, [1.0, 1.0]));
        assert!(!contains(&square, [3.0, 1.0]));
    }
}
