//! Convert non-solid rough-road relief to ordinary flat, lit ground artwork.
//!
//! Java's painter can draw cars over raised decorative faces. A depth renderer
//! correctly occludes them instead. Keep the authored color and sloped lighting,
//! but put this artwork on its actual flat support plane during mesh preparation.
use bevy::{mesh::VertexAttributeValues, prelude::*};
use nfm_sim::model::{LightChannel, Model, Polygon, PolygonMaterial};
use std::borrow::Cow;

pub(super) struct GroundArt<'a> {
    /// Positions used for coplanar ordering, not for computing source normals.
    pub polygons: Cow<'a, [Polygon]>,
    pub plane: Option<i32>,
}

impl<'a> GroundArt<'a> {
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
        Self { polygons, plane }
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
pub(super) fn flatten_mesh(mesh: &mut Mesh, plane: i32) {
    let Some(VertexAttributeValues::Float32x3(positions)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
    else {
        unreachable!("prepared stage meshes have float positions");
    };
    for position in positions {
        position[1] = -(plane as f32) * 0.01;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rough_road_is_flat_artwork_but_solid_ramps_keep_their_geometry() {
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
    fn tan_shoulders_do_not_occlude_cars_above_their_flat_collision_surface() {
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
    fn flattening_preserves_source_colors_and_sloped_lighting_normals() {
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
            flatten_mesh(&mut mesh, 0);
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
            assert!(positions.iter().all(|v| v[1] == 0.0));
        }
    }
}
