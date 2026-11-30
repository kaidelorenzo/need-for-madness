//! Static BSP construction, with Servo's polygon splitter and camera-position traversal.
//! Splitting intersections avoids the cyclic orders that centroid sorting cannot solve.
use bevy::{
    asset::RenderAssetUsages,
    math::DVec4,
    mesh::{Indices, PrimitiveTopology, VertexAttributeValues},
    prelude::*,
};
use euclid::default::{Point3D, Vector3D};
use plane_split::{Plane, PlaneCut, Polygon};
use std::ops::Range;

#[derive(Clone, Copy)]
struct Face {
    normal: [f32; 3],
    color: [f32; 4],
    layer: u16,
    overview: bool,
}
#[derive(Default)]
pub(in crate::presentation) struct Builder {
    polygons: Vec<Polygon<usize>>,
    faces: Vec<Face>,
}
impl Builder {
    pub fn push(&mut self, mesh: &Mesh, transform: Transform, layer: u16, overview: bool) {
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            unreachable!("stage position layout")
        };
        let Some(VertexAttributeValues::Float32x3(normals)) =
            mesh.attribute(Mesh::ATTRIBUTE_NORMAL)
        else {
            unreachable!("stage normal layout")
        };
        let Some(VertexAttributeValues::Float32x4(colors)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR)
        else {
            unreachable!("stage color layout")
        };
        for (triangle, indices) in positions
            .as_chunks::<3>()
            .0
            .iter()
            .zip((0..positions.len()).step_by(3))
        {
            let points: [_; 3] = std::array::from_fn(|i| {
                let p = transform.transform_point(Vec3::from_array(triangle[i]));
                Point3D::new(f64::from(p.x), f64::from(p.y), f64::from(p.z))
            });
            if (points[1] - points[0])
                .cross(points[2] - points[0])
                .square_length()
                <= f64::EPSILON
            {
                continue;
            }
            let anchor = self.faces.len();
            if let Some(polygon) =
                Polygon::from_points([points[0], points[1], points[2], points[2]], anchor)
            {
                self.polygons.push(polygon);
                self.faces.push(Face {
                    normal: (transform.rotation * Vec3::from_array(normals[indices])).to_array(),
                    color: colors[indices],
                    layer,
                    overview,
                });
            }
        }
    }
    pub fn finish(self) -> Option<Prepared> {
        if self.polygons.is_empty() {
            return None;
        }
        let mut data = MeshData::default();
        let tree = Node::build(self.polygons, &self.faces, &mut data);
        let mut indices = Vec::with_capacity(data.positions.len());
        tree.order(DVec4::new(0.0, 10.0, 0.0, 1.0), true, &mut indices);
        let mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, data.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, data.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, data.colors)
        .with_inserted_indices(Indices::U32(indices));
        Some(Prepared { mesh, tree })
    }
}
pub(in crate::presentation) struct Prepared {
    pub mesh: Mesh,
    pub tree: Node,
}
#[derive(Default)]
struct MeshData {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
}
struct Span {
    indices: Range<u32>,
    overview: bool,
}
pub(in crate::presentation) struct Node {
    plane: DVec4,
    faces: Vec<Span>,
    front: Option<Box<Node>>,
    back: Option<Box<Node>>,
}
impl Node {
    #[expect(
        clippy::default_trait_access,
        reason = "Infer the external splitter's SmallVec capacity without adding a dependency solely to construct it"
    )]
    fn build(polygons: Vec<Polygon<usize>>, faces: &[Face], data: &mut MeshData) -> Self {
        let mut pivot = polygons[0].clone();
        // Spatial partitions prevent unrelated distant patches from being split
        // by every infinite face plane. Small leaves use the actual face planes.
        if polygons.len() > 64 {
            let centers: Vec<_> = polygons
                .iter()
                .map(|p| {
                    p.points
                        .iter()
                        .fold(Vector3D::zero(), |sum, p| sum + p.to_vector())
                        / 4.0
                })
                .collect();
            let spread = |axis: usize| {
                let coordinate = |p: &Vector3D<f64>| if axis == 0 { p.x } else { p.z };
                centers
                    .iter()
                    .map(coordinate)
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                        (lo.min(v), hi.max(v))
                    })
            };
            let x = spread(0);
            let z = spread(2);
            let axis = if x.1 - x.0 >= z.1 - z.0 { 0 } else { 2 };
            let mut values: Vec<_> = centers
                .iter()
                .map(|p| if axis == 0 { p.x } else { p.z })
                .collect();
            values.sort_by(f64::total_cmp);
            if values[values.len() - 1] - values[0] > 0.000_001 {
                let middle = values[values.len() / 2];
                pivot.plane = Plane {
                    normal: if axis == 0 {
                        Vector3D::new(1.0, 0.0, 0.0)
                    } else {
                        Vector3D::new(0.0, 0.0, 1.0)
                    },
                    offset: -middle,
                };
            }
        }
        let mut same = Vec::new();
        let mut front = Vec::new();
        let mut back = Vec::new();
        for polygon in polygons {
            let mut positive = Default::default();
            let mut negative = Default::default();
            match pivot.cut(&polygon, &mut positive, &mut negative) {
                PlaneCut::Sibling => same.push(polygon),
                PlaneCut::Cut => {
                    front.extend(positive);
                    back.extend(negative);
                }
            }
        }
        same.sort_by_key(|p| (faces[p.anchor].layer, p.anchor));
        let spans = same
            .iter()
            .filter_map(|polygon| data.append(polygon, faces[polygon.anchor]))
            .collect();
        let normal = pivot.plane.normal;
        Self {
            plane: DVec4::new(normal.x, normal.y, normal.z, pivot.plane.offset),
            faces: spans,
            front: (!front.is_empty()).then(|| Box::new(Self::build(front, faces, data))),
            back: (!back.is_empty()).then(|| Box::new(Self::build(back, faces, data))),
        }
    }
    /// Reorder the existing index buffer for this view.
    ///
    /// Perspective uses the eye position (w=1), orthographic the opposite ray
    /// direction (w=0). Sorting only by forward direction breaks perspective.
    pub fn order(&self, view: DVec4, overview: bool, output: &mut Vec<u32>) {
        let mut start = 0;
        self.visit_ranges(view, overview, &mut |range| {
            let end = start + range.len();
            // Each face owns a disjoint contiguous range of vertices. If its
            // first index is already here, the rest of the range is in place.
            if output.get(start) != Some(&range.start) {
                if output.len() < end {
                    output.resize(end, 0);
                }
                for (slot, index) in output[start..end].iter_mut().zip(range.clone()) {
                    *slot = index;
                }
            }
            start = end;
        });
        output.truncate(start);
    }

    fn visit_ranges(&self, view: DVec4, overview: bool, append: &mut impl FnMut(&Range<u32>)) {
        let (far, near) = if self.plane.dot(view) >= 0.0 {
            (&self.back, &self.front)
        } else {
            (&self.front, &self.back)
        };
        if let Some(node) = far {
            node.visit_ranges(view, overview, append);
        }
        for face in &self.faces {
            if overview || !face.overview {
                append(&face.indices);
            }
        }
        if let Some(node) = near {
            node.visit_ranges(view, overview, append);
        }
    }
}
impl MeshData {
    #[allow(clippy::cast_possible_truncation)] // GPU mesh coordinates are f32; splitting uses f64.
    fn append(&mut self, polygon: &Polygon<usize>, face: Face) -> Option<Span> {
        let start = u32::try_from(self.positions.len()).expect("stage vertex count fits u32");
        for triangle in [[0, 1, 2], [0, 2, 3]] {
            let p = triangle.map(|i| polygon.points[i]);
            if (p[1] - p[0]).cross(p[2] - p[0]).square_length() <= f64::EPSILON {
                continue;
            }
            for point in p {
                self.positions
                    .push([point.x as f32, point.y as f32, point.z as f32]);
                self.normals.push(face.normal);
                self.colors.push(face.color);
            }
        }
        let end = u32::try_from(self.positions.len()).expect("stage vertex count fits u32");
        (start != end).then_some(Span {
            indices: start..end,
            overview: face.overview,
        })
    }
}
