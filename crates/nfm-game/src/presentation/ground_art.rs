//! Keep non-solid rough-road artwork as shallow, ordinarily depth-tested relief.
//!
//! Java's painter can draw cars over raised decorative faces. A depth renderer
//! correctly occludes them instead. Keep the authored color and sloped lighting,
//! but compress decorative height near its flat support during mesh preparation.
use bevy::{mesh::VertexAttributeValues, prelude::*};
use nfm_sim::model::{LightChannel, Model, Polygon, PolygonMaterial};
use std::borrow::Cow;

const MAX_RELIEF_CM: f32 = 5.0;

pub(super) struct GroundArt<'a> {
    /// Positions used for coplanar ordering, not for computing source normals.
    pub polygons: Cow<'a, [Polygon]>,
    pub plane: Option<i32>,
    pub height_scale: f32,
}

impl<'a> GroundArt<'a> {
    #[allow(clippy::cast_precision_loss)] // Authored model coordinates also convert to f32 mesh positions.
    pub fn new(model: &'a Model) -> Self {
        let plane = relief_plane(model);
        let polygons: Cow<'a, [Polygon]> = if let Some(plane) = plane {
            let mut polygons = model.polygons().to_vec();
            for polygon in &mut polygons {
                for vertex in &mut polygon.vertices {
                    vertex[1] = plane;
                }
            }
            Cow::Owned(polygons)
        } else {
            Cow::Borrowed(model.polygons())
        };
        // Art scale, not a physics tolerance. Five centimetres of relief gives
        // genuine parallax without metre-high non-solid hills covering a car.
        let height = model
            .polygons()
            .iter()
            .flat_map(|p| &p.vertices)
            .map(|v| plane.unwrap_or(v[1]).saturating_sub(v[1]))
            .max()
            .unwrap_or(0) as f32;
        let height_scale = if height > 0.0 {
            (MAX_RELIEF_CM / height).min(1.0)
        } else {
            1.0
        };
        Self {
            polygons,
            plane,
            height_scale,
        }
    }
}

fn relief_plane(model: &Model) -> Option<i32> {
    let trackers = model.trackers();
    let plane = trackers.first()?.y;
    // Only rough-road artwork with a completely flat collision model qualifies.
    // Tilted/volumetric ramp trackers and other scenery remain fully 3D.
    (trackers.iter().any(|tracker| matches!(tracker.skid, 3 | 4))
        && trackers.iter().all(|tracker| {
            tracker.y == plane && tracker.rady == 0 && tracker.xy == 0 && tracker.zy == 0
        })
        && model.polygons().iter().all(|polygon| {
            polygon.material == PolygonMaterial::Opaque
                && polygon.light == LightChannel::None
                // A rough strip may share its model with ordinary flat road
                // faces. Only its source-tagged relief may rise off the support.
                && (polygon.surface.legacy_shading == -7
                    || polygon.vertices.iter().all(|vertex| vertex[1] == plane))
        }))
    .then_some(plane)
}

#[allow(clippy::cast_precision_loss)] // Authored integer coordinates use the same conversion as model_position.
pub(super) fn compress_mesh(mesh: &mut Mesh, plane: i32, scale: f32) {
    let Some(VertexAttributeValues::Float32x3(positions)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
    else {
        unreachable!("prepared stage meshes have float positions");
    };
    for position in positions {
        let support = -(plane as f32) * 0.01;
        position[1] = support + (position[1] - support) * scale;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rough_road_has_planar_layer_ordering_but_solid_ramps_keep_geometry() {
        let rough =
            Model::parse_object(include_str!("../../../../assets/models/bumproad.rad")).unwrap();
        let art = GroundArt::new(&rough);
        assert_eq!(art.plane, Some(0));
        assert!(
            art.polygons
                .iter()
                .flat_map(|polygon| &polygon.vertices)
                .all(|v| v[1] == 0)
        );
        assert!(
            rough
                .polygons()
                .iter()
                .flat_map(|polygon| &polygon.vertices)
                .any(|v| v[1] < 0)
        );
        for source in [
            include_str!("../../../../assets/models/offbump.rad"),
            include_str!("../../../../assets/models/road.rad"),
        ] {
            let model = Model::parse_object(source).unwrap();
            let art = GroundArt::new(&model);
            assert_eq!(art.plane, None);
            assert!(matches!(art.polygons, Cow::Borrowed(_)));
        }
    }

    #[test]
    fn tan_shoulders_bound_decorative_height_above_their_flat_collision_surface() {
        for source in [
            include_str!("../../../../assets/models/sideoff.rad"),
            include_str!("../../../../assets/models/bsideoff.rad"),
        ] {
            let model = Model::parse_object(source).unwrap();
            let highest = model
                .polygons()
                .iter()
                .flat_map(|p| &p.vertices)
                .map(|v| -v[1])
                .max()
                .unwrap();
            assert!(
                highest >= 100,
                "reproduces metre-high non-solid shoulder artwork"
            );
            let art = GroundArt::new(&model);
            assert_eq!(art.plane, Some(0));
            assert!(art.height_scale <= 0.05);
            assert!(
                art.polygons
                    .iter()
                    .flat_map(|p| &p.vertices)
                    .all(|v| v[1] == 0)
            );
            assert!(
                model
                    .polygons()
                    .iter()
                    .flat_map(|p| &p.vertices)
                    .any(|v| v[1] < 0),
                "source geometry and collision data remain untouched"
            );
        }
    }

    #[test]
    fn shallow_relief_preserves_source_colors_and_sloped_lighting_normals() {
        for source in [
            include_str!("../../../../assets/models/bumproad.rad"),
            include_str!("../../../../assets/models/sideoff.rad"),
            include_str!("../../../../assets/models/bsideoff.rad"),
        ] {
            let model = Model::parse_object(source).unwrap();
            let mut mesh = crate::presentation::stage_polygon_mesh_selected(
                model.polygons(),
                None,
                [255; 3],
                None,
                |_| true,
            );
            let normals = mesh.attribute(Mesh::ATTRIBUTE_NORMAL).unwrap().clone();
            let colors = mesh.attribute(Mesh::ATTRIBUTE_COLOR).unwrap().clone();
            compress_mesh(&mut mesh, 0, GroundArt::new(&model).height_scale);
            assert_eq!(mesh.attribute(Mesh::ATTRIBUTE_NORMAL), Some(&normals));
            assert_eq!(mesh.attribute(Mesh::ATTRIBUTE_COLOR), Some(&colors));
            let VertexAttributeValues::Float32x3(normals) = normals else {
                panic!("normals");
            };
            assert!(normals.iter().any(|n| n[1].abs() < 0.99));
            let Some(VertexAttributeValues::Float32x3(positions)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!("positions");
            };
            assert!(positions.iter().all(|v| v[1] >= 0.0 && v[1] <= 0.050_001));
            assert!(
                positions.iter().any(|v| v[1] > 0.049),
                "real relief remains visible"
            );
        }
    }
}
