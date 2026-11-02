//! Convex horizontal goal regions; alignment points are not compulsory gates.
use super::{RouteError, distance};

#[derive(Clone, Copy)]
pub(super) enum Target<'a> {
    Point([f32; 3]),
    Region(&'a [[f32; 3]]),
}
impl Target<'_> {
    pub fn valid(self) -> bool {
        match self {
            Self::Point(point) => point.into_iter().all(f32::is_finite),
            Self::Region(points) => {
                let Some(first) = points.first() else {
                    return false;
                };
                if !points.iter().flatten().copied().all(f32::is_finite)
                    || points
                        .iter()
                        .any(|p| (p[1] - first[1]).abs() > f32::EPSILON)
                {
                    return false;
                }
                if points.len() < 3 {
                    return true;
                }
                let winding = area(points).signum();
                area(points).abs() > f64::EPSILON
                    && edges(points)
                        .all(|(a, b)| points.iter().all(|p| winding * cross(a, b, *p) >= -1e-8))
            }
        }
    }
    pub fn closest(self, point: [f32; 3]) -> [f32; 3] {
        match self {
            Self::Point(end) => end,
            Self::Region(points) => {
                if points.len() == 1 {
                    return points[0];
                }
                let winding = area(points).signum();
                if points.len() > 2
                    && edges(points).all(|(a, b)| winding * cross(a, b, point) >= -1e-8)
                {
                    return [point[0], points[0][1], point[2]];
                }
                edges(points)
                    .map(|(a, b)| projection(a, b, point))
                    .min_by(|a, b| distance(point, *a).total_cmp(&distance(point, *b)))
                    .expect("validated nonempty goal region")
            }
        }
    }
    pub fn candidates(self, corners: &[[f32; 3]], origin: [f32; 3]) -> Vec<[f32; 3]> {
        let mut goals = vec![self.closest(origin)];
        if let Self::Region(points) = self {
            goals.extend_from_slice(points);
            goals.extend(corners.iter().map(|&point| self.closest(point)));
        }
        // Exact node identity, with stable insertion order for deterministic ties.
        let mut seen = std::collections::BTreeSet::new();
        goals.retain(|point| seen.insert(point.map(f32::to_bits)));
        goals
    }
    pub fn check(self, origin: [f32; 3], margin: f32) -> Result<(), RouteError> {
        if self.valid() && origin.into_iter().chain([margin]).all(f32::is_finite) && margin >= 0.0 {
            Ok(())
        } else {
            Err(RouteError::InvalidRequest)
        }
    }
}
fn edges(points: &[[f32; 3]]) -> impl Iterator<Item = ([f32; 3], [f32; 3])> + '_ {
    points
        .iter()
        .copied()
        .zip(points.iter().copied().cycle().skip(1))
        .take(points.len())
}
fn cross(a: [f32; 3], b: [f32; 3], p: [f32; 3]) -> f64 {
    (f64::from(b[0]) - f64::from(a[0])) * (f64::from(p[2]) - f64::from(a[2]))
        - (f64::from(b[2]) - f64::from(a[2])) * (f64::from(p[0]) - f64::from(a[0]))
}
fn area(points: &[[f32; 3]]) -> f64 {
    edges(points)
        .map(|(a, b)| f64::from(a[0]) * f64::from(b[2]) - f64::from(a[2]) * f64::from(b[0]))
        .sum::<f64>()
        / 2.0
}
fn projection(a: [f32; 3], b: [f32; 3], p: [f32; 3]) -> [f32; 3] {
    let delta = [
        f64::from(b[0]) - f64::from(a[0]),
        f64::from(b[2]) - f64::from(a[2]),
    ];
    let length = delta[0] * delta[0] + delta[1] * delta[1];
    let fraction = if length > 0.0 {
        (((f64::from(p[0]) - f64::from(a[0])) * delta[0]
            + (f64::from(p[2]) - f64::from(a[2])) * delta[1])
            / length)
            .clamp(0.0, 1.0)
    } else {
        0.0
    };
    std::array::from_fn(|axis| {
        (f64::from(a[axis]) + (f64::from(b[axis]) - f64::from(a[axis])) * fraction) as f32
    })
}
