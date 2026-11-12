//! CPU-side conversion of authored polygons into ordinary Bevy meshes.
//! Owns surface classification, vertex paint/wear, triangulation and overlap ordering.
//! Scene entities, asset caching and per-frame synchronization belong to the caller.
use super::triangulation::{polygon_normal, triangulate_polygon};
use super::{car_outline, ground_art, model_position, world_position};
use bevy::{asset::RenderAssetUsages, mesh::PrimitiveTopology, prelude::*};
use nfm_sim::{definition::CarPaint, race::Track};

// Car/glass and checkpoint-facing artwork retain model-local separation.
// Static opaque/emissive stage artwork uses material depth bias to keep seams flat.
pub(super) const COPLANAR_LAYER_HEIGHT: f32 = 0.04;
pub(super) const CAR_LIGHT_SURFACE_OFFSET: f32 = 0.01;
const OVERLAY_PLANE_TOLERANCE: f32 = 0.05;
const OVERLAP_SEPARATION_EPSILON: f32 = 0.0001;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ModelSurface {
    Opaque,
    Glass,
    FrontLight,
    RearLight,
}
impl ModelSurface {
    pub(super) const ALL: [Self; 4] =
        [Self::Opaque, Self::Glass, Self::FrontLight, Self::RearLight];
    pub(super) const COUNT: usize = Self::ALL.len();

    pub(super) fn includes(self, polygon: &nfm_sim::model::Polygon) -> bool {
        use nfm_sim::model::{LightChannel, PolygonMaterial};
        match self {
            Self::Glass => polygon.material == PolygonMaterial::Glass,
            Self::FrontLight => {
                polygon.material != PolygonMaterial::Glass && polygon.light == LightChannel::Front
            }
            Self::RearLight => {
                polygon.material != PolygonMaterial::Glass && polygon.light == LightChannel::Rear
            }
            Self::Opaque => {
                polygon.material != PolygonMaterial::Glass && polygon.light == LightChannel::None
            }
        }
    }
}
pub(super) fn has_surface(polygons: &[nfm_sim::model::Polygon], surface: ModelSurface) -> bool {
    has_renderable_polygon(polygons, |polygon| surface.includes(polygon))
}

pub(super) fn painted_color(polygon: &nfm_sim::model::Polygon, paint: Option<CarPaint>) -> [u8; 3] {
    let Some(paint) = paint else {
        return polygon.color;
    };
    match polygon.paint {
        nfm_sim::model::PaintChannel::Fixed => polygon.color,
        nfm_sim::model::PaintChannel::Primary => paint.primary.unwrap_or(polygon.color),
        nfm_sim::model::PaintChannel::Secondary => paint.secondary.unwrap_or(polygon.color),
    }
}

/// Java's per-face bfase palette, applied to a geometry-derived local damage phase.
/// <https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L2088>
pub(super) fn weathered_color(color: [u8; 3], phase: f32) -> [u8; 3] {
    if phase <= 20.0 {
        return color;
    }
    let mut hsv = bevy::color::Hsva::from(Srgba::rgb_u8(color[0], color[1], color[2]));
    hsv.saturation = hsv.saturation.min(if phase > 30.0 { 0.15 } else { 0.25 });
    if phase > 25.0 {
        hsv.value = hsv.value.min(0.7);
    }
    if phase > 35.0 {
        hsv.value = hsv.value.min(0.6);
    }
    if phase > 40.0 {
        hsv.hue = 0.075 * 360.0;
    }
    if phase > 50.0 {
        hsv.value = hsv.value.min(0.5);
    }
    if phase > 60.0 {
        hsv.hue = 0.05 * 360.0;
    }
    let [r, g, b, _] = Srgba::from(hsv).to_u8_array();
    [r, g, b]
}

/// Settled wreck palette: Plane.d's embos == 13 sets saturation/value directly.
/// Unlike ordinary local wear, destruction affects uncrumpled panels and lamps too.
/// <https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Plane.java#L337>
fn wreck_color(color: [u8; 3]) -> [u8; 3] {
    let mut hsv = bevy::color::Hsva::from(Srgba::rgb_u8(color[0], color[1], color[2]));
    hsv.saturation = 0.2;
    hsv.value = 0.4;
    let [r, g, b, _] = Srgba::from(hsv).to_u8_array();
    [r, g, b]
}

/// Local crumpling proxy in authored centimetres. Java accumulates impact
/// magnitude per polygon; the renderer derives wear from current geometry so
/// rollback and repairs require no extra mutable presentation history.
fn polygon_damage(
    polygon: &nfm_sim::model::Polygon,
    original: Option<&nfm_sim::model::Polygon>,
) -> f32 {
    original.map_or(0.0, |original| {
        polygon
            .vertices
            .iter()
            .zip(&original.vertices)
            .map(|(a, b)| {
                (IVec3::from_array(*a).as_vec3() - IVec3::from_array(*b).as_vec3()).length()
            })
            .fold(0.0, f32::max)
    })
}

pub(super) fn car_mesh(
    polygons: &[nfm_sim::model::Polygon],
    paint: Option<CarPaint>,
    surface: ModelSurface,
    original: &[nfm_sim::model::Polygon],
) -> Mesh {
    car_mesh_with_wreck(polygons, paint, surface, original, false)
}

pub(super) fn car_mesh_with_wreck(
    polygons: &[nfm_sim::model::Polygon],
    paint: Option<CarPaint>,
    surface: ModelSurface,
    original: &[nfm_sim::model::Polygon],
    wreck: bool,
) -> Mesh {
    let offsets = car_surface_offsets(polygons);
    polygon_mesh_selected_with_options(
        polygons,
        PolygonMeshOptions {
            paint,
            polygon_offsets: Some(&offsets),
            original: Some(original),
            outlines: true,
            wreck,
            ..default()
        },
        |polygon| surface.includes(polygon),
    )
}

pub(super) fn car_surface_offsets(polygons: &[nfm_sim::model::Polygon]) -> Vec<Vec3> {
    let center = model_center(polygons);
    polygons
        .iter()
        .map(|polygon| {
            if polygon.light == nfm_sim::model::LightChannel::None {
                Vec3::ZERO
            } else {
                outward_polygon_normal(polygon, center).unwrap_or(Vec3::ZERO)
                    * CAR_LIGHT_SURFACE_OFFSET
            }
        })
        .collect()
}

#[cfg(test)]
pub(super) fn polygon_mesh(
    polygons: &[nfm_sim::model::Polygon],
    paint: Option<CarPaint>,
    polygon_offsets: Option<&[Vec3]>,
) -> Mesh {
    polygon_mesh_selected_with_options(
        polygons,
        PolygonMeshOptions {
            paint,
            polygon_offsets,
            ..default()
        },
        |_| true,
    )
}

#[derive(Default)]
struct PolygonMeshOptions<'a> {
    wreck: bool,
    paint: Option<CarPaint>,
    polygon_offsets: Option<&'a [Vec3]>,
    original: Option<&'a [nfm_sim::model::Polygon]>,
    ground_shadow_color: Option<[u8; 3]>,
    front_direction: Option<Vec3>,
    outlines: bool,
}

fn polygon_mesh_selected_with_options(
    polygons: &[nfm_sim::model::Polygon],
    options: PolygonMeshOptions<'_>,
    include: impl Fn(&nfm_sim::model::Polygon) -> bool,
) -> Mesh {
    debug_assert!(
        options
            .polygon_offsets
            .is_none_or(|offsets| offsets.len() == polygons.len())
    );
    let mut positions = Vec::new();
    let mut colors = Vec::new();
    let mut barycentric = Vec::new();
    let mut edge_masks = Vec::new();
    for (index, polygon) in polygons.iter().enumerate() {
        if !include(polygon) {
            continue;
        }
        let polygon_offset = options
            .polygon_offsets
            .map_or(Vec3::ZERO, |offsets| offsets[index]);
        let authored = if polygon.material == nfm_sim::model::PolygonMaterial::GroundShadow {
            options.ground_shadow_color.unwrap_or(polygon.color)
        } else {
            painted_color(polygon, options.paint)
        };
        let color = if polygon.material == nfm_sim::model::PolygonMaterial::Glass {
            // Java damages glass geometry/sorting, not the paint hue palette.
            let authored = if options.wreck {
                wreck_color(authored)
            } else {
                authored
            };
            Color::srgba_u8(authored[0], authored[1], authored[2], 110)
        } else {
            let color = if polygon.light == nfm_sim::model::LightChannel::None
                && (polygon.color[0] != polygon.color[1] || polygon.color[1] != polygon.color[2])
            {
                weathered_color(
                    authored,
                    polygon_damage(polygon, options.original.and_then(|p| p.get(index))),
                )
            } else {
                authored
            };
            let color = if options.wreck {
                wreck_color(color)
            } else {
                color
            };
            Color::srgb_u8(color[0], color[1], color[2])
        }
        .to_linear()
        .to_f32_array();
        for mut triangle in triangulate_polygon(polygon) {
            if let Some(front) = options.front_direction {
                let a = model_position(polygon.vertices[triangle[0]]);
                let b = model_position(polygon.vertices[triangle[1]]);
                let c = model_position(polygon.vertices[triangle[2]]);
                if (b - a).cross(c - a).dot(front) < 0.0 {
                    triangle.swap(1, 2);
                }
            }
            if options.outlines {
                let mask = car_outline::edge_mask(
                    triangle,
                    polygon.vertices.len(),
                    polygon.surface.outline,
                );
                barycentric.extend([[1.0, 0.0], [0.0, 1.0], [0.0, 0.0]]);
                edge_masks.extend([[f32::from(mask), 0.0]; 3]);
            }
            for index in triangle {
                let v = polygon.vertices[index];
                positions.push((model_position(v) + polygon_offset).to_array());
                colors.push(color);
            }
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_computed_normals();
    if options.outlines {
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, barycentric);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, edge_masks);
    }
    mesh
}

pub(super) fn has_renderable_polygon(
    polygons: &[nfm_sim::model::Polygon],
    include: impl Fn(&nfm_sim::model::Polygon) -> bool,
) -> bool {
    polygons
        .iter()
        .any(|polygon| include(polygon) && !triangulate_polygon(polygon).is_empty())
}

pub(super) fn stage_polygon_mesh_selected(
    polygons: &[nfm_sim::model::Polygon],
    polygon_offsets: Option<&[Vec3]>,
    ground_shadow_color: [u8; 3],
    front_direction: Option<Vec3>,
    include: impl Fn(&nfm_sim::model::Polygon) -> bool,
) -> Mesh {
    polygon_mesh_selected_with_options(
        polygons,
        PolygonMeshOptions {
            polygon_offsets,
            ground_shadow_color: Some(ground_shadow_color),
            front_direction,
            ..Default::default()
        },
        include,
    )
}

pub(super) fn separated_on_axis(
    a: &nfm_sim::model::Polygon,
    b: &nfm_sim::model::Polygon,
    axis: Vec3,
) -> bool {
    let project = |polygon: &nfm_sim::model::Polygon| {
        polygon
            .vertices
            .iter()
            .map(|vertex| model_position(*vertex).dot(axis))
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(min, max), value| {
                (min.min(value), max.max(value))
            })
    };
    let (a_min, a_max) = project(a);
    let (b_min, b_max) = project(b);
    a_max <= b_min + OVERLAP_SEPARATION_EPSILON || b_max <= a_min + OVERLAP_SEPARATION_EPSILON
}

pub(super) fn coplanar_overlaps(a: &nfm_sim::model::Polygon, b: &nfm_sim::model::Polygon) -> bool {
    let (Some(a_normal), Some(b_normal)) = (polygon_normal(a), polygon_normal(b)) else {
        return false;
    };
    if a_normal.dot(b_normal).abs() < 1.0 - OVERLAY_PLANE_TOLERANCE {
        return false;
    }
    let near_plane =
        |plane: &nfm_sim::model::Polygon, normal: Vec3, candidate: &nfm_sim::model::Polygon| {
            let Some(&origin) = plane.vertices.first() else {
                return false;
            };
            let origin = model_position(origin);
            candidate.vertices.iter().all(|vertex| {
                (model_position(*vertex) - origin).dot(normal).abs() <= OVERLAY_PLANE_TOLERANCE
            })
        };
    if !near_plane(a, a_normal, b) && !near_plane(b, b_normal, a) {
        return false;
    }
    for polygon in [a, b] {
        for index in 0..polygon.vertices.len() {
            let start = model_position(polygon.vertices[index]);
            let end = model_position(polygon.vertices[(index + 1) % polygon.vertices.len()]);
            let axis = a_normal.cross(end - start);
            if axis.length_squared() > f32::EPSILON && separated_on_axis(a, b, axis.normalize()) {
                return false;
            }
        }
    }
    true
}

pub(super) fn coplanar_layers(polygons: &[nfm_sim::model::Polygon]) -> Vec<u16> {
    let mut layers = vec![0_u16; polygons.len()];
    for index in 0..polygons.len() {
        layers[index] = (0..index)
            .filter(|previous| coplanar_overlaps(&polygons[index], &polygons[*previous]))
            .map(|previous| layers[previous] + 1)
            .max()
            .unwrap_or(0);
    }
    layers
}

pub(super) fn polygon_center(polygon: &nfm_sim::model::Polygon) -> Vec3 {
    polygon
        .vertices
        .iter()
        .map(|vertex| model_position(*vertex))
        .sum::<Vec3>()
        / polygon.vertices.len().max(1) as f32
}

pub(super) fn model_center(polygons: &[nfm_sim::model::Polygon]) -> Vec3 {
    polygons.iter().map(polygon_center).sum::<Vec3>() / polygons.len().max(1) as f32
}

pub(super) fn outward_polygon_normal(
    polygon: &nfm_sim::model::Polygon,
    model_center: Vec3,
) -> Option<Vec3> {
    let mut normal = polygon_normal(polygon)?;
    let outward = polygon_center(polygon) - model_center;
    // A folded ramp can cross its model center, so centroid-based orientation
    // sends markings on its far half beneath the road. Authored road layers
    // always belong on the driveable/upward side.
    let orientation = if polygon.surface.road && normal.y.abs() > f32::EPSILON {
        normal.y
    } else {
        normal.dot(outward)
    };
    if orientation < 0.0 {
        normal = -normal;
    } else if orientation.abs() <= f32::EPSILON {
        let absolute = normal.abs();
        let component = if absolute.x >= absolute.y && absolute.x >= absolute.z {
            normal.x
        } else if absolute.y >= absolute.z {
            normal.y
        } else {
            normal.z
        };
        if component < 0.0 {
            normal = -normal;
        }
    }
    Some(normal)
}

pub(super) fn coplanar_offsets(polygons: &[nfm_sim::model::Polygon]) -> Vec<Vec3> {
    let model_center = model_center(polygons);
    coplanar_layers(polygons)
        .into_iter()
        .zip(polygons)
        .map(|(layer, polygon)| {
            let Some(normal) = outward_polygon_normal(polygon, model_center) else {
                return Vec3::ZERO;
            };
            normal * f32::from(layer) * COPLANAR_LAYER_HEIGHT
        })
        .collect()
}

pub(super) struct GroundFootprint {
    pub(super) elevation: f32,
    triangles: Vec<[Vec2; 3]>,
    min: Vec2,
    max: Vec2,
    area: f32,
    layer: u16,
}

pub(super) fn ground_footprints_overlap(a: &GroundFootprint, b: &GroundFootprint) -> bool {
    if (a.elevation - b.elevation).abs() > OVERLAY_PLANE_TOLERANCE {
        return false;
    }
    if a.max.x <= b.min.x + OVERLAP_SEPARATION_EPSILON
        || b.max.x <= a.min.x + OVERLAP_SEPARATION_EPSILON
        || a.max.y <= b.min.y + OVERLAP_SEPARATION_EPSILON
        || b.max.y <= a.min.y + OVERLAP_SEPARATION_EPSILON
    {
        return false;
    }
    let triangles_overlap = |a: &[Vec2; 3], b: &[Vec2; 3]| {
        let separated = |axis: Vec2| {
            let project = |points: &[Vec2; 3]| {
                points
                    .iter()
                    .map(|point| point.dot(axis))
                    .fold((f32::INFINITY, f32::NEG_INFINITY), |(min, max), value| {
                        (min.min(value), max.max(value))
                    })
            };
            let (a_min, a_max) = project(a);
            let (b_min, b_max) = project(b);
            a_max <= b_min + OVERLAP_SEPARATION_EPSILON
                || b_max <= a_min + OVERLAP_SEPARATION_EPSILON
        };
        for triangle in [a, b] {
            for index in 0..triangle.len() {
                let edge = triangle[(index + 1) % triangle.len()] - triangle[index];
                if edge.length_squared() > f32::EPSILON
                    && separated(Vec2::new(-edge.y, edge.x).normalize())
                {
                    return false;
                }
            }
        }
        true
    };
    a.triangles.iter().any(|a_triangle| {
        b.triangles
            .iter()
            .any(|b_triangle| triangles_overlap(a_triangle, b_triangle))
    })
}

pub(super) fn stage_polygon_footprint(
    polygon: &nfm_sim::model::Polygon,
    position: Vec3,
    rotation: Quat,
    layer: u16,
) -> GroundFootprint {
    let vertices = polygon
        .vertices
        .iter()
        .map(|vertex| position + rotation * model_position(*vertex))
        .collect::<Vec<_>>();
    let elevation = vertices.first().map_or(position.y, |vertex| vertex.y);
    let points = vertices
        .iter()
        .map(|vertex| Vec2::new(vertex.x, vertex.z))
        .collect::<Vec<_>>();
    let (min, max) = points.iter().fold(
        (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)),
        |(min, max), point| (min.min(*point), max.max(*point)),
    );
    let triangles = triangulate_polygon(polygon)
        .into_iter()
        .map(|indices| indices.map(|index| points[index]))
        .collect::<Vec<_>>();
    let area = triangles
        .iter()
        .map(|[a, b, c]| (*b - *a).perp_dot(*c - *a).abs() * 0.5)
        .sum();
    GroundFootprint {
        elevation,
        triangles,
        min,
        max,
        area,
        layer,
    }
}

#[cfg(test)]
pub(super) fn stage_ground_layers(track: &Track) -> Vec<Vec<u16>> {
    let artwork = track
        .objects
        .iter()
        .map(|object| ground_art::GroundArt::new(&object.model))
        .collect::<Vec<_>>();
    stage_ground_art_layers(track, &artwork)
}

pub(super) fn stage_ground_art_layers(
    track: &Track,
    artwork: &[ground_art::GroundArt<'_>],
) -> Vec<Vec<u16>> {
    let mut layers = artwork
        .iter()
        .map(|art| coplanar_layers(&art.polygons))
        .collect::<Vec<_>>();
    let mut ordered = Vec::new();
    for (object_index, object) in track.objects.iter().enumerate() {
        let polygons = &artwork[object_index].polygons;
        let local_layers = &layers[object_index];
        let position = world_position(object.position);
        let rotation = Quat::from_rotation_y((object.yaw as f32).to_radians());
        let checkpoint = placed_checkpoint_index(track, object).is_some();
        for (polygon_index, polygon) in polygons.iter().enumerate() {
            if !is_stage_ground_polygon(polygon) {
                continue;
            }
            let overlay =
                checkpoint || polygon.material == nfm_sim::model::PolygonMaterial::GroundShadow;
            ordered.push((
                overlay,
                object_index,
                polygon_index,
                stage_polygon_footprint(polygon, position, rotation, local_layers[polygon_index]),
            ));
        }
    }
    // A checkpoint can straddle several separately authored road objects, some
    // of which contain tiny horizontal edge caps. Declared checkpoint and
    // ground-shadow artwork therefore follows every supporting surface. Keep
    // each road object together: its asphalt must be able to cover markings
    // on the underlying road, rather than promoting every small marking above
    // every road surface at a junction.
    ordered.sort_by(
        |(a_shadow, a_object, a_polygon, a), (b_shadow, b_object, b_polygon, b)| {
            a_shadow
                .cmp(b_shadow)
                .then_with(|| a_object.cmp(b_object))
                .then_with(|| b.area.total_cmp(&a.area))
                .then_with(|| a_polygon.cmp(b_polygon))
        },
    );
    let mut previous = Vec::<GroundFootprint>::new();
    for (_, object_index, polygon_index, mut footprint) in ordered {
        footprint.layer = previous
            .iter()
            .filter(|prior| ground_footprints_overlap(&footprint, prior))
            .map(|prior| prior.layer.saturating_add(1))
            .max()
            .unwrap_or(footprint.layer)
            .max(footprint.layer);
        layers[object_index][polygon_index] = footprint.layer;
        previous.push(footprint);
    }
    layers
}

#[cfg(test)]
pub(super) fn track_mesh(polygons: &[nfm_sim::model::Polygon]) -> Mesh {
    let offsets = coplanar_offsets(polygons);
    polygon_mesh(polygons, None, Some(&offsets))
}

pub(super) fn is_finish_overlay(polygon: &nfm_sim::model::Polygon) -> bool {
    // checkpoint.rad's `// finish:` section uses this authored shading class.
    // It is metadata in the original painter stream, not a separate model.
    polygon.surface.legacy_shading == -13
}

pub(super) fn is_checkpoint_art(polygon: &nfm_sim::model::Polygon) -> bool {
    matches!(polygon.surface.legacy_shading, -11 | -12)
}

pub(super) fn is_checkpoint_model(polygons: &[nfm_sim::model::Polygon]) -> bool {
    polygons.iter().any(is_checkpoint_art)
}

pub(super) fn placed_checkpoint_index(
    track: &Track,
    object: &nfm_sim::stage::PlacedObject,
) -> Option<usize> {
    if !is_checkpoint_model(object.model.polygons()) {
        return None;
    }
    track.checkpoints.iter().position(|checkpoint| {
        checkpoint.x == object.position[0]
            && checkpoint.y == object.position[1]
            && checkpoint.z == object.position[2]
    })
}

pub(super) fn is_stage_ground_polygon(polygon: &nfm_sim::model::Polygon) -> bool {
    let Some(first) = polygon.vertices.first() else {
        return false;
    };
    polygon.material != nfm_sim::model::PolygonMaterial::Glass
        && polygon.vertices.iter().all(|vertex| vertex[1] == first[1])
        && polygon_normal(polygon).is_some_and(|normal| normal.y.abs() > 0.999)
}

pub(super) fn is_track_surface_polygon(
    polygon: &nfm_sim::model::Polygon,
    surface: ModelSurface,
) -> bool {
    if !surface.includes(polygon) || is_checkpoint_art(polygon) || is_finish_overlay(polygon) {
        return false;
    }

    !is_stage_ground_polygon(polygon)
}

pub(super) fn track_surface_mesh(
    polygons: &[nfm_sim::model::Polygon],
    surface: ModelSurface,
    ground_shadow_color: [u8; 3],
) -> Mesh {
    let offsets = coplanar_offsets(polygons);
    stage_polygon_mesh_selected(
        polygons,
        Some(&offsets),
        ground_shadow_color,
        None,
        |polygon| is_track_surface_polygon(polygon, surface),
    )
}

pub(super) fn checkpoint_art_mesh(
    polygons: &[nfm_sim::model::Polygon],
    ground_shadow_color: [u8; 3],
) -> Mesh {
    let offsets = coplanar_offsets(polygons);
    stage_polygon_mesh_selected(
        polygons,
        Some(&offsets),
        ground_shadow_color,
        Some(Vec3::Z),
        is_checkpoint_art,
    )
}

pub(super) fn finish_surface_mesh(
    polygons: &[nfm_sim::model::Polygon],
    ground_shadow_color: [u8; 3],
) -> Mesh {
    let offsets = coplanar_offsets(polygons);
    stage_polygon_mesh_selected(
        polygons,
        Some(&offsets),
        ground_shadow_color,
        Some(Vec3::Z),
        is_finish_overlay,
    )
}

#[cfg(test)]
mod wreck_tests {
    use super::wreck_color;
    #[test]
    fn settled_java_wreck_palette_sets_saturation_and_brightness_without_repainting_the_hue() {
        // Plane.d embos 13: H is retained, S=0.2, B=0.4 (Java HSB in sRGB).
        assert_eq!(wreck_color([255, 0, 0]), [102, 82, 82]);
        assert_eq!(wreck_color([0, 0, 255]), [82, 82, 102]);
        assert_eq!(wreck_color([255, 128, 0]), [102, 92, 82]);
    }
}
