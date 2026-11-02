//! Convex support clipping; height agreement uses the source's centimetre precision.
use super::{SupportPatch, SurfaceConnection, SurfaceKind, Track};
use std::collections::{BTreeMap, BTreeSet};
const CELL: f64 = 2000.0;
const SOURCE_PRECISION: f64 = 1.0;
type Polygon = Vec<[f64; 2]>;

pub(super) fn patch(track: &Track, surface: SurfaceKind) -> Option<SupportPatch> {
    let SurfaceKind::Tracker(index) = surface else {
        return None;
    };
    let tracker = &track.trackers[index];
    let (center_x, center_z) = (f64::from(tracker.x), -f64::from(tracker.z));
    let (rx, rz) = (f64::from(tracker.radx), f64::from(tracker.radz));
    // Counter-clockwise rectangle; convex clipping preserves its winding.
    let mut polygon = vec![
        [center_x - rx, center_z - rz],
        [center_x + rx, center_z - rz],
        [center_x + rx, center_z + rz],
        [center_x - rx, center_z + rz],
    ];
    let center = [
        tracker.x as f32,
        250.0 - tracker.y as f32,
        -tracker.z as f32,
    ];
    let sample = super::super::sample(track, surface, center)?;
    let [nx, ny, nz] = sample.normal.map(f64::from);
    if ny <= 0.0 {
        return None;
    }
    let (a, b) = (-nx / ny, -nz / ny);
    let c = f64::from(sample.position[1]) - a * f64::from(center[0]) - b * f64::from(center[2]);
    let radius = f64::from(tracker.rady);
    // Slopes are finite in Y too; their whole X/Z box is not support.
    polygon = clip(&polygon, [a, b], f64::from(center[1]) + radius - c);
    polygon = clip(&polygon, [-a, -b], c - f64::from(center[1]) + radius);
    if polygon.len() < 3 || area(&polygon).abs() <= f64::EPSILON {
        return None;
    }
    Some(SupportPatch {
        surface,
        normal: sample.normal,
        plane: [a, b, c],
        boundary: polygon
            .iter()
            .map(|p| [p[0] as f32, (a * p[0] + b * p[1] + c) as f32, p[1] as f32])
            .collect(),
    })
}

pub(super) fn connections(patches: &[SupportPatch]) -> Vec<SurfaceConnection> {
    let mut result = Vec::new();
    for patch in patches {
        let polygon = flat(patch);
        let passage = height_band(polygon, patch.plane);
        if has_span(&passage) {
            result.push(SurfaceConnection {
                from: SurfaceKind::Ground,
                to: patch.surface,
                passage: passage
                    .iter()
                    .map(|&p| [p[0] as f32, (patch.height(p) / 2.0) as f32, p[1] as f32])
                    .collect(),
            });
        }
    }
    for (a, b) in pairs(patches) {
        let (a, b) = (&patches[a], &patches[b]);
        let mut polygon = flat(a);
        let other = flat(b);
        for (&start, &end) in other.iter().zip(other.iter().cycle().skip(1)) {
            let normal = [end[1] - start[1], start[0] - end[0]];
            polygon = clip(
                &polygon,
                normal,
                normal[0] * start[0] + normal[1] * start[1],
            );
            if polygon.is_empty() {
                break;
            }
        }
        let difference = std::array::from_fn(|i| a.plane[i] - b.plane[i]);
        let passage = height_band(polygon, difference);
        if has_span(&passage) {
            result.push(SurfaceConnection {
                from: a.surface,
                to: b.surface,
                passage: passage
                    .iter()
                    .map(|&p| {
                        [
                            p[0] as f32,
                            a.height(p).midpoint(b.height(p)) as f32,
                            p[1] as f32,
                        ]
                    })
                    .collect(),
            });
        }
    }
    result
}
fn has_span(polygon: &Polygon) -> bool {
    polygon.first().is_some_and(|first| {
        polygon.iter().any(|point| {
            (point[0] - first[0]).abs().max((point[1] - first[1]).abs()) > SOURCE_PRECISION
        })
    })
}
fn flat(patch: &SupportPatch) -> Polygon {
    patch
        .boundary
        .iter()
        .map(|p| [f64::from(p[0]), f64::from(p[2])])
        .collect()
}
fn height_band(polygon: Polygon, plane: [f64; 3]) -> Polygon {
    let polygon = clip(&polygon, [plane[0], plane[1]], SOURCE_PRECISION - plane[2]);
    clip(
        &polygon,
        [-plane[0], -plane[1]],
        SOURCE_PRECISION + plane[2],
    )
}
fn area(polygon: &Polygon) -> f64 {
    polygon
        .iter()
        .zip(polygon.iter().cycle().skip(1))
        .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
        .sum::<f64>()
        / 2.0
}
fn clip(polygon: &Polygon, normal: [f64; 2], bound: f64) -> Polygon {
    let distance = |p: [f64; 2]| normal[0] * p[0] + normal[1] * p[1] - bound;
    let mut result = Vec::new();
    for (&a, &b) in polygon.iter().zip(polygon.iter().cycle().skip(1)) {
        let (da, db) = (distance(a), distance(b));
        if da <= 1e-8 {
            result.push(a);
        }
        if (da < 0.0 && db > 0.0) || (da > 0.0 && db < 0.0) {
            let t = da / (da - db);
            result.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    result.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-8 && (a[1] - b[1]).abs() < 1e-8);
    result
}
fn pairs(patches: &[SupportPatch]) -> BTreeSet<(usize, usize)> {
    let mut cells = BTreeMap::<(i32, i32), Vec<usize>>::new();
    let mut large = Vec::new();
    let mut result = BTreeSet::new();
    for (i, patch) in patches.iter().enumerate() {
        let bounds: [[i32; 2]; 2] = [0, 2].map(|axis| {
            let lo = patch
                .boundary
                .iter()
                .map(|p| f64::from(p[axis]))
                .fold(f64::INFINITY, f64::min);
            let hi = patch
                .boundary
                .iter()
                .map(|p| f64::from(p[axis]))
                .fold(f64::NEG_INFINITY, f64::max);
            [(lo / CELL).floor() as i32, (hi / CELL).floor() as i32]
        });
        let [[x0, x1], [z0, z1]] = bounds;
        if (i64::from(x1) - i64::from(x0) + 1) * (i64::from(z1) - i64::from(z0) + 1) > 4096 {
            large.push(i);
            continue;
        }
        for x in x0..=x1 {
            for z in z0..=z1 {
                let occupants = cells.entry((x, z)).or_default();
                for &other in occupants.iter() {
                    result.insert((other, i));
                }
                occupants.push(i);
            }
        }
    }
    for a in large {
        for b in 0..patches.len() {
            if a != b {
                result.insert((a.min(b), a.max(b)));
            }
        }
    }
    result
}

/// Exact interval of an infinite horizontal line inside a convex footprint.
/// Bounding slabs also handle seams which collapse to a segment or point.
pub(super) fn line_interval(
    polygon: &[[f32; 3]],
    origin: [f32; 3],
    direction: [f32; 2],
) -> Option<[f32; 2]> {
    let mut range = [f64::NEG_INFINITY, f64::INFINITY];
    let origin = [f64::from(origin[0]), f64::from(origin[2])];
    let direction = direction.map(f64::from);
    let mut constrain = |normal: [f64; 2], bound: f64| {
        let velocity = normal[0] * direction[0] + normal[1] * direction[1];
        let room = bound - normal[0] * origin[0] - normal[1] * origin[1];
        if velocity.abs() <= f64::EPSILON {
            return room >= -1e-8;
        }
        let t = room / velocity;
        if velocity > 0.0 {
            range[1] = range[1].min(t);
        } else {
            range[0] = range[0].max(t);
        }
        range[0] <= range[1]
    };
    for (axis, coordinate) in [0, 2].into_iter().enumerate() {
        let low = polygon
            .iter()
            .map(|p| f64::from(p[coordinate]))
            .fold(f64::INFINITY, f64::min);
        let high = polygon
            .iter()
            .map(|p| f64::from(p[coordinate]))
            .fold(f64::NEG_INFINITY, f64::max);
        let mut normal = [0.0; 2];
        normal[axis] = 1.0;
        if !constrain(normal, high) || !constrain(normal.map(|v| -v), -low) {
            return None;
        }
    }
    for (a, b) in polygon.iter().zip(polygon.iter().cycle().skip(1)) {
        let normal = [
            f64::from(b[2]) - f64::from(a[2]),
            f64::from(a[0]) - f64::from(b[0]),
        ];
        if !constrain(
            normal,
            normal[0] * f64::from(a[0]) + normal[1] * f64::from(a[2]),
        ) {
            return None;
        }
    }
    Some(range.map(|t| t as f32))
}
