//! Flat support metadata for ordering non-solid ground artwork.
//! Rendering retains the original mesh; these projected copies only establish
//! how authored ground layers overlap. Solid collision geometry is untouched.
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
    fn tan_shoulders_have_flat_support_beneath_their_full_height_artwork() {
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
}
