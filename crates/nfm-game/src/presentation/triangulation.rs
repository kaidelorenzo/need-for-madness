//! Triangulate RAD outlines without changing authored vertices or winding.
use bevy::math::{DVec2, DVec3, Vec3};
use nfm_sim::model::Polygon;

fn point([x, y, z]: [i32; 3]) -> DVec3 {
    DVec3::new(f64::from(x), -f64::from(y), -f64::from(z))
}

fn area_vector(polygon: &Polygon) -> DVec3 {
    let Some(first) = polygon.vertices.first() else {
        return DVec3::ZERO;
    };
    let origin = point(*first);
    polygon
        .vertices
        .iter()
        .zip(polygon.vertices.iter().cycle().skip(1))
        .map(|(a, b)| (point(*a) - origin).cross(point(*b) - origin))
        .sum()
}

pub(super) fn polygon_normal(polygon: &Polygon) -> Option<Vec3> {
    // Newell's area vector uses the whole outline, including concave corners.
    // Raw integer coordinates avoid a scale-dependent epsilon erasing small faces.
    let normal = area_vector(polygon);
    (normal.length_squared() > 0.0).then(|| normal.normalize().as_vec3())
}

pub(super) fn triangulate_polygon(polygon: &Polygon) -> Vec<[usize; 3]> {
    let normal = area_vector(polygon).abs();
    let mut axes = [0, 1, 2];
    axes.sort_by(|a, b| normal[*b].total_cmp(&normal[*a]));
    // Mildly warped legacy faces can cross themselves in one projection while
    // having a simple outline in another. Prefer the largest simple projection.
    for axis in axes {
        if normal[axis] == 0.0 {
            continue;
        }
        let points = polygon
            .vertices
            .iter()
            .map(|vertex| {
                let p = point(*vertex);
                match axis {
                    0 => DVec2::new(p.y, p.z),
                    1 => DVec2::new(p.x, p.z),
                    _ => DVec2::new(p.x, p.y),
                }
            })
            .collect::<Vec<_>>();
        if crosses_itself(&points) {
            continue;
        }
        let triangles = triangulate_projected(&points);
        if !triangles.is_empty() {
            return triangles;
        }
    }
    Vec::new()
}

fn crosses_itself(points: &[DVec2]) -> bool {
    let cross = |a: DVec2, b: DVec2, c: DVec2| (b - a).perp_dot(c - a);
    for i in 0..points.len() {
        let (a, b) = (points[i], points[(i + 1) % points.len()]);
        for j in i + 1..points.len() {
            let (c, d) = (points[j], points[(j + 1) % points.len()]);
            if cross(a, b, c) * cross(a, b, d) < 0.0 && cross(c, d, a) * cross(c, d, b) < 0.0 {
                return true;
            }
        }
    }
    false
}

fn triangulate_projected(points: &[DVec2]) -> Vec<[usize; 3]> {
    let coordinates = points
        .iter()
        .flat_map(|point| [point.x, point.y])
        .collect::<Vec<_>>();
    let Ok(indices) = earcutr::earcut(&coordinates, &[], 2) else {
        return Vec::new();
    };
    if earcutr::deviation(&coordinates, &[], 2, &indices) > f64::EPSILON {
        return Vec::new();
    }
    let area = points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .map(|(a, b)| a.perp_dot(*b))
        .sum::<f64>();
    indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter_map(|&[a, b, c]| {
            let cross = (points[b] - points[a]).perp_dot(points[c] - points[a]);
            if cross == 0.0 {
                return None;
            }
            Some(if cross * area < 0.0 {
                [a, c, b]
            } else {
                [a, b, c]
            })
        })
        .collect()
}
